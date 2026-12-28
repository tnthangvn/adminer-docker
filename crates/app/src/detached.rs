use std::{
    ffi::OsString,
    io,
    path::Path,
    process::{Command, Stdio},
    thread,
};

pub fn start(program: &Path, arguments: &[OsString]) -> io::Result<()> {
    let mut command = Command::new(program);
    command
        .args(arguments)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    #[cfg(windows)]
    {
        windows::keep_output_to_this_process();
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0000_0208);
    }
    let mut child = command.spawn()?;
    thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(windows)]
pub mod windows {
    use std::{ffi::c_void, io, os::windows::io::AsRawHandle, ptr};

    const HANDLE_FLAG_INHERIT: u32 = 1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetHandleInformation(handle: *mut c_void, mask: u32, flags: u32) -> i32;
        fn GetConsoleWindow() -> *mut c_void;
    }

    pub fn keep_output_to_this_process() {
        for handle in [io::stdout().as_raw_handle(), io::stderr().as_raw_handle()] {
            if handle != ptr::null_mut() {
                // SAFETY: the handle belongs to this process and stays open while it runs.
                unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, 0) };
            }
        }
    }

    pub fn has_console() -> bool {
        // SAFETY: the function takes nothing and only reads the state of this process.
        unsafe { GetConsoleWindow() != ptr::null_mut() }
    }
}
