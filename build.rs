#![forbid(unsafe_code)]
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let mut out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let status = if env::var("CARGO_CFG_TARGET_ENV").unwrap()=="msvc" {
        out.push("icon.res");
        Command::new("rc.exe").arg("/fo").arg(&out).arg("app.rc").status()
    } else {
        out.push("icon.o");
        Command::new("windres.exe").args(["-i","app.rc","-O","coff","-o"]).arg(&out).status()
    };
    assert!(status.expect("Install the Windows resource compiler").success());
    println!("cargo:rustc-link-arg={}",out.display());
}
