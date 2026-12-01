//! The supervisor creates and owns destination-side staging. A killed module
//! cannot run destructors; SCM_RIGHTS keeps its chosen directory inode pinned in
//! the parent so cleanup neither leaks files nor follows a renamed ancestor.
use anyhow::{bail, Context, Result};
use std::{
    cell::Cell,
    fs::File,
    io,
    os::{
        fd::{AsRawFd, FromRawFd, RawFd},
        unix::{fs::PermissionsExt, net::UnixDatagram},
    },
    path::PathBuf,
};
const MAX_STAGES: usize = 256;
thread_local! { static CHANNEL: Cell<RawFd> = const { Cell::new(-1) }; }
pub fn configure(fd: RawFd) {
    CHANNEL.set(fd);
}

pub struct Stage {
    path: PathBuf,
    name: String,
    socket: RawFd,
    _parent: File,
}
impl Stage {
    pub fn path(&self) -> &std::path::Path {
        &self.path
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        let mut message = Vec::with_capacity(self.name.len() + 1);
        message.push(2);
        message.extend_from_slice(self.name.as_bytes());
        // Cleanup remains owned by the supervisor if the channel is closed or
        // full; dropping a Stage must never block a cancellation deadline.
        unsafe {
            libc::send(
                self.socket,
                message.as_ptr().cast(),
                message.len(),
                libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL,
            );
        }
    }
}
pub fn create(directory: &File) -> Result<Stage> {
    rustsible_protocol::change::ensure_mutation_allowed()?;
    let socket = CHANNEL.get();
    if socket < 0 {
        bail!("Destination staging requires a supervisor");
    }
    let parent = directory.try_clone()?;
    send_descriptor(socket, parent.as_raw_fd())?;
    let mut reply = [0u8; 512];
    let length = loop {
        let length = unsafe { libc::recv(socket, reply.as_mut_ptr().cast(), reply.len(), 0) };
        if length > 0 {
            break length;
        }
        if length == 0 {
            bail!("Supervisor returned an empty staging reply");
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error).context("Supervisor did not create destination staging");
        }
    };
    let name = std::str::from_utf8(&reply[..length as usize]).context("Invalid staging reply")?;
    if !name
        .strip_prefix(".rustsible-write-")
        .is_some_and(|suffix| {
            !suffix.is_empty() && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
    {
        bail!("Supervisor could not create private destination staging");
    }
    Ok(Stage {
        path: PathBuf::from(format!("/proc/self/fd/{}", parent.as_raw_fd())).join(name),
        name: name.to_owned(),
        socket,
        _parent: parent,
    })
}
struct OwnedStage {
    // Field order matters: the temporary path uses this process's parent fd.
    directory: tempfile::TempDir,
    _parent: File,
}
#[derive(Default)]
pub struct Registry {
    stages: std::collections::HashMap<String, OwnedStage>,
}
impl Registry {
    pub fn new() -> Self {
        Self {
            stages: std::collections::HashMap::new(),
        }
    }
    pub fn serve(&mut self, socket: &UnixDatagram) -> Result<()> {
        let parent = match receive_request(socket.as_raw_fd())? {
            StagingRequest::Create(parent) => parent,
            StagingRequest::Release(name) => {
                self.stages.remove(&name);
                return Ok(());
            }
        };
        let created = (|| -> Result<String> {
            if self.stages.len() >= MAX_STAGES {
                bail!("Too many active destination stages");
            }
            crate::protection::ensure_safe_directory(&parent)?;
            let directory = tempfile::Builder::new()
                .prefix(".rustsible-write-")
                .permissions(std::fs::Permissions::from_mode(0o700))
                .tempdir_in(format!("/proc/self/fd/{}", parent.as_raw_fd()))?;
            let name = directory
                .path()
                .file_name()
                .and_then(|name| name.to_str())
                .context("Invalid generated staging name")?
                .to_owned();
            self.stages.insert(
                name.clone(),
                OwnedStage {
                    directory,
                    _parent: parent,
                },
            );
            Ok(name)
        })();
        let reply = created.unwrap_or_else(|_| "!staging allocation failed".into());
        match socket.send(reply.as_bytes()) {
            Ok(length) if length == reply.len() => Ok(()),
            Err(error)
                if matches!(error.raw_os_error(), Some(libc::ECONNREFUSED | libc::EPIPE)) =>
            {
                Ok(())
            }
            Err(error) => Err(error).context("Cannot acknowledge destination staging"),
            _ => bail!("Incomplete destination staging acknowledgement"),
        }
    }
    pub fn cleanup(mut self) -> Result<()> {
        let mut error = None;
        for (_, stage) in self.stages.drain() {
            if let Err(cause) = stage.directory.close() {
                error = Some(cause);
            }
        }
        if let Some(error) = error {
            return Err(error).context("Cannot clean destination staging");
        }
        Ok(())
    }
}
fn send_descriptor(socket: RawFd, fd: RawFd) -> Result<()> {
    let mut byte = [1u8];
    let mut iov = libc::iovec {
        iov_base: byte.as_mut_ptr().cast(),
        iov_len: 1,
    };
    // usize alignment is required by cmsghdr on both supported 64-bit ABIs.
    let mut control = [0usize; 8];
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = libc::CMSG_SPACE(std::mem::size_of::<RawFd>() as u32) as _;
        let header = libc::CMSG_FIRSTHDR(&message);
        if header.is_null() {
            bail!("Cannot construct staging descriptor message");
        }
        (*header).cmsg_level = libc::SOL_SOCKET;
        (*header).cmsg_type = libc::SCM_RIGHTS;
        (*header).cmsg_len = libc::CMSG_LEN(std::mem::size_of::<RawFd>() as u32) as _;
        std::ptr::write_unaligned(libc::CMSG_DATA(header).cast::<RawFd>(), fd);
        loop {
            let sent = libc::sendmsg(socket, &message, libc::MSG_NOSIGNAL);
            if sent == 1 {
                break;
            }
            if sent >= 0 {
                bail!("Incomplete staging descriptor message");
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error).context("Cannot send staging directory descriptor");
            }
        }
    }
    Ok(())
}
enum StagingRequest {
    Create(File),
    Release(String),
}
fn receive_request(socket: RawFd) -> Result<StagingRequest> {
    let mut bytes = [0u8; 512];
    let mut iov = libc::iovec {
        iov_base: bytes.as_mut_ptr().cast(),
        iov_len: bytes.len(),
    };
    let mut control = [0usize; 8];
    unsafe {
        let mut message: libc::msghdr = std::mem::zeroed();
        message.msg_iov = &mut iov;
        message.msg_iovlen = 1;
        message.msg_control = control.as_mut_ptr().cast();
        message.msg_controllen = std::mem::size_of_val(&control) as _;
        let received = loop {
            message.msg_controllen = std::mem::size_of_val(&control) as _;
            let received = libc::recvmsg(socket, &mut message, libc::MSG_CMSG_CLOEXEC);
            if received >= 0 {
                break received;
            }
            let error = io::Error::last_os_error();
            if error.kind() != io::ErrorKind::Interrupted {
                return Err(error).context("Cannot receive staging request");
            }
        };
        let mut descriptors = Vec::new();
        let mut header = libc::CMSG_FIRSTHDR(&message);
        while !header.is_null() {
            if (*header).cmsg_level == libc::SOL_SOCKET && (*header).cmsg_type == libc::SCM_RIGHTS {
                // musl exposes 32-bit cmsg lengths, glibc uses size_t.
                let size = ((*header).cmsg_len as u64).saturating_sub(libc::CMSG_LEN(0) as u64);
                for offset in 0..size / std::mem::size_of::<RawFd>() as u64 {
                    descriptors.push(File::from_raw_fd(std::ptr::read_unaligned(
                        libc::CMSG_DATA(header).cast::<RawFd>().add(offset as usize),
                    )));
                }
            }
            header = libc::CMSG_NXTHDR(&message, header);
        }
        if received == 0 || message.msg_flags & (libc::MSG_TRUNC | libc::MSG_CTRUNC) != 0 {
            bail!("Invalid destination staging request");
        }
        match (bytes[0], received, descriptors.len()) {
            (1, 1, 1) => Ok(StagingRequest::Create(
                descriptors.pop().context("Missing directory descriptor")?,
            )),
            (2, length, 0) if length > 1 => {
                let name = std::str::from_utf8(&bytes[1..length as usize])
                    .context("Invalid staging release")?;
                if !name
                    .strip_prefix(".rustsible-write-")
                    .is_some_and(|suffix| {
                        !suffix.is_empty()
                            && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
                    })
                {
                    bail!("Invalid staging release name");
                }
                Ok(StagingRequest::Release(name.to_owned()))
            }
            _ => bail!("Invalid destination staging request"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stages_pin_the_parent_and_release_descriptors_between_operations() {
        let root = tempfile::Builder::new()
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir()
            .unwrap();
        let directory = File::open(root.path()).unwrap();
        let (supervisor, child) = UnixDatagram::pair().unwrap();
        let actor = std::thread::spawn(move || {
            configure(child.as_raw_fd());
            for _ in 0..(MAX_STAGES + 1) {
                let original = directory.try_clone().unwrap();
                let stage = create(&original).unwrap();
                drop(original);
                std::fs::write(stage.path().join("content"), b"data").unwrap();
                drop(stage);
            }
        });
        let mut registry = Registry::new();
        for _ in 0..2 * (MAX_STAGES + 1) {
            registry.serve(&supervisor).unwrap();
        }
        actor.join().unwrap();
        assert!(registry.stages.is_empty());
        registry.cleanup().unwrap();
        assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    }
}
