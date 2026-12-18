#![forbid(unsafe_code)]
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets/app.ico");
    let mut out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let version = env!("CARGO_PKG_VERSION");
    let numeric = format!("{},{},{},0", env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"), env!("CARGO_PKG_VERSION_PATCH"));
    let resource = out.join("printerino.rc");
    let template = std::fs::read_to_string("app.rc").expect("Read Windows resource template");
    std::fs::write(&resource, format!(
        "#define PRINTERINO_VERSION {numeric}\n#define PRINTERINO_VERSION_TEXT \"{version}\"\n{template}"
    )).expect("Write Windows version resource");
    let status = if env::var("CARGO_CFG_TARGET_ENV").unwrap()=="msvc" {
        out.push("icon.res");
        Command::new("rc.exe").args(["/i", ".", "/fo"]).arg(&out).arg(&resource).status()
    } else {
        out.push("icon.o");
        Command::new("windres.exe").args(["-I", ".", "-i"]).arg(&resource)
            .args(["-O","coff","-o"]).arg(&out).status()
    };
    assert!(status.expect("Install the Windows resource compiler").success());
    println!("cargo:rustc-link-arg={}",out.display());
}
