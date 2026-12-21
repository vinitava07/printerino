#![forbid(unsafe_code)]
use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    // Only Windows executables embed the icon and version resource.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    println!("cargo:rerun-if-changed=app.rc");
    println!("cargo:rerun-if-changed=assets");
    let mut out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-env-changed=PRINTERINO_BUILD");
    println!("cargo:rerun-if-env-changed=PRINTERINO_ATTEMPT");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env::var("PRINTERINO_BUILD")
        .unwrap_or_else(|_| env!("CARGO_PKG_VERSION_PATCH").to_owned())
        .parse::<u16>().expect("Build must fit a Windows version field");
    let attempt = env::var("PRINTERINO_ATTEMPT").unwrap_or_else(|_| "1".to_owned())
        .parse::<std::num::NonZeroU16>().expect("Invalid build attempt");
    let revision = attempt.get() - 1;
    let mut version = format!("{major}.{minor}.{patch}");
    if revision > 0 {
        version.push_str(&format!("+retry.{attempt}"));
    }
    let numeric = format!("{major},{minor},{patch},{revision}");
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
