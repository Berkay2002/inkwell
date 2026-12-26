//! The child's private folder and the config file in it.
//!
//! The folder is the child's working directory and holds `mcp.json`, which carries the bearer token
//! of Inkwell's tool server. On a shared temp directory (Linux, macOS) a predictable name or a
//! default-permission file would let another local user read the token or plant a link in its place,
//! so the name is 128 random bits, nothing that already exists is ever reused, and only the owner
//! can enter the folder or read the file.

use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

/// How often a name that is already taken is replaced by another random one.
const TRIES: usize = 8;

/// Creates exactly `dir`, which must not exist (`create_dir`, never `create_dir_all`: a planted
/// directory or link at that path is an error). On unix only the owner can enter it.
pub fn create_private_dir(dir: &Path) -> io::Result<()> {
    #[allow(unused_mut)] // only the unix mode setter needs `mut`
    let mut b = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        b.mode(0o700);
    }
    b.create(dir)
}

/// A new private folder `inkwell-claude-<32 hex digits>` in `root`.
pub fn private_dir_in(root: &Path) -> io::Result<PathBuf> {
    let mut taken = None;
    for _ in 0..TRIES {
        let mut r = [0u8; 16];
        getrandom::fill(&mut r).map_err(|e| io::Error::other(format!("the OS random source failed: {e}")))?;
        let name: String = r.iter().map(|x| format!("{x:02x}")).collect();
        let dir = root.join(format!("inkwell-claude-{name}"));
        match create_private_dir(&dir) {
            Ok(()) => return Ok(dir),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => taken = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(taken.unwrap_or_else(|| io::Error::other("no free folder name")))
}

/// Writes `bytes` to a file that must not exist yet (`create_new`: a planted file or link is an
/// error, not something to write through). Only the owner can read it: on Windows the folder's own
/// rights are not enough, other programs add accounts to AppData (a sandbox user, say).
pub fn write_new_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = create_new_private(path)?;
    f.write_all(bytes)?;
    f.flush()
}

#[cfg(unix)]
fn create_new_private(path: &Path) -> io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)
}

#[cfg(windows)]
fn create_new_private(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use windows_sys::Win32::Foundation::{GENERIC_WRITE, INVALID_HANDLE_VALUE, LocalFree};
    use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
    use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
    use windows_sys::Win32::Storage::FileSystem::{CREATE_NEW, CreateFileW, FILE_ATTRIBUTE_NORMAL};
    // protected (nothing inherited), full access for this user and nobody else
    let sddl: Vec<u16> = format!("D:P(A;;FA;;;{})\0", user_sid()?).encode_utf16().collect();
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut sd = std::ptr::null_mut();
    // SAFETY: both strings end in a zero and outlive the calls; `sd` is freed once, after its last use; the
    // handle is checked and owned by the returned file alone.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut()) == 0 {
            return Err(io::Error::last_os_error());
        }
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let h = CreateFileW(name.as_ptr(), GENERIC_WRITE, 0, &sa, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, std::ptr::null_mut());
        let e = io::Error::last_os_error();
        LocalFree(sd);
        if h == INVALID_HANDLE_VALUE { Err(e) } else { Ok(std::fs::File::from_raw_handle(h)) }
    }
}

/// The account this process runs as, as `S-1-5-…`.
#[cfg(windows)]
fn user_sid() -> io::Result<String> {
    use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
    use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
    use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    // SAFETY: the token is closed once; `buf` is aligned for TOKEN_USER and larger than one with the longest SID
    // (16 + 68 bytes), and is only read when the call filled it; `s` is a zero-ended string freed once.
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(io::Error::last_os_error());
        }
        let (mut buf, mut n) = ([0u64; 32], 0u32);
        let ok = GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), size_of_val(&buf) as u32, &mut n);
        let e = io::Error::last_os_error();
        CloseHandle(token);
        if ok == 0 {
            return Err(e);
        }
        let mut s: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW((*buf.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut s) == 0 {
            return Err(io::Error::last_os_error());
        }
        let len = (0..).take_while(|i| *s.add(*i) != 0).count();
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(s, len));
        LocalFree(s.cast());
        Ok(sid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("inkwell-private-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_folder_name_is_128_random_bits_and_never_repeats() {
        let root = scratch("names");
        let a = private_dir_in(&root).unwrap();
        let b = private_dir_in(&root).unwrap();
        assert_ne!(a, b);
        for d in [&a, &b] {
            assert!(d.is_dir());
            assert_eq!(d.parent().unwrap(), root);
            let name = d.file_name().unwrap().to_str().unwrap();
            let hex = name.strip_prefix("inkwell-claude-").expect(name);
            assert_eq!(hex.len(), 32, "{name}");
            assert!(hex.chars().all(|c| c.is_ascii_hexdigit()), "{name}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn only_this_user_may_open_the_file_whatever_the_folder_allows() {
        let root = scratch("acl");
        let f = root.join("token.json");
        write_new_private(&f, b"secret").unwrap();
        assert_eq!(std::fs::read(&f).unwrap(), b"secret");
        // moved into place, as the endpoint file is
        let g = root.join("moved.json");
        std::fs::rename(&f, &g).unwrap();
        let out = std::process::Command::new("icacls").arg(&g).output().unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        assert_eq!(text.matches(":(").count(), 1, "one entry: {text}");
        assert!(text.contains(":(F)"), "full, and not inherited (I): {text}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_existing_path_is_never_reused() {
        let root = scratch("exists");
        let planted = root.join("inkwell-claude-planted");
        std::fs::create_dir(&planted).unwrap();
        let e = create_private_dir(&planted).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists);
        // a file in its place is refused too
        let file = root.join("inkwell-claude-file");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(create_private_dir(&file).unwrap_err().kind(), ErrorKind::AlreadyExists);
        // and a missing parent is an error, not a trail of created folders
        assert!(create_private_dir(&root.join("nope").join("deeper")).is_err());
        assert!(!root.join("nope").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_planted_config_file_is_refused_and_left_alone() {
        let root = scratch("planted");
        let cfg = root.join("mcp.json");
        std::fs::write(&cfg, b"planted").unwrap();
        let e = write_new_private(&cfg, b"{\"token\":\"secret\"}").unwrap_err();
        assert_eq!(e.kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read(&cfg).unwrap(), b"planted");
        // a fresh path is written whole
        let fresh = root.join("fresh.json");
        write_new_private(&fresh, b"{\"a\":1}").unwrap();
        assert_eq!(std::fs::read(&fresh).unwrap(), b"{\"a\":1}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn only_the_owner_can_enter_the_folder_or_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let root = scratch("modes");
        let dir = private_dir_in(&root).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        let cfg = dir.join("mcp.json");
        write_new_private(&cfg, b"{}").unwrap();
        assert_eq!(mode(&cfg), 0o600);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_planted_at_the_config_path_is_not_written_through() {
        let root = scratch("link");
        let target = root.join("victim");
        std::fs::write(&target, b"keep").unwrap();
        let cfg = root.join("mcp.json");
        std::os::unix::fs::symlink(&target, &cfg).unwrap();
        assert!(write_new_private(&cfg, b"token").is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"keep");
        // a dangling link is refused as well
        let dangling = root.join("dangling.json");
        std::os::unix::fs::symlink(root.join("missing"), &dangling).unwrap();
        assert!(write_new_private(&dangling, b"token").is_err());
        assert!(!root.join("missing").exists());
        // and a link in place of the folder
        let link = root.join("inkwell-claude-link");
        std::os::unix::fs::symlink(&root, &link).unwrap();
        assert_eq!(create_private_dir(&link).unwrap_err().kind(), ErrorKind::AlreadyExists);
        let _ = std::fs::remove_dir_all(&root);
    }
}
