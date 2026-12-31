use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-changed=assets/betrnet.manifest");
    println!("cargo:rerun-if-changed=build.rs");

    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    // Use a pure-ASCII temp directory so Windows rc.exe never chokes on Persian/Unicode paths.
    let rc_work = env::temp_dir().join("betrnet_rc_build");
    std::fs::create_dir_all(&rc_work).expect("create rc_work dir");
    std::fs::copy(manifest_dir.join("assets/icon.ico"), rc_work.join("icon.ico"))
        .expect("copy icon.ico");
    std::fs::copy(
        manifest_dir.join("assets/betrnet.manifest"),
        rc_work.join("betrnet.manifest"),
    )
    .expect("copy betrnet.manifest");

    let rc_path = rc_work.join("betrnet.rc");
    let res_tmp = rc_work.join("betrnet.res");
    let res_out = out_dir.join("betrnet.res");

    std::fs::write(
        &rc_path,
        "1 ICON \"icon.ico\"\r\n1 24 \"betrnet.manifest\"\r\n",
    )
    .expect("write betrnet.rc");

    let output = Command::new("rc.exe")
        .current_dir(&rc_work)
        .args(["/nologo", "/fo", "betrnet.res", "betrnet.rc"])
        .output()
        .expect("failed to invoke rc.exe");

    assert!(
        output.status.success(),
        "rc.exe failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    std::fs::copy(&res_tmp, &res_out).expect("copy betrnet.res to OUT_DIR");
    println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
    println!("cargo:rustc-link-arg-bins={}", res_out.display());
}
