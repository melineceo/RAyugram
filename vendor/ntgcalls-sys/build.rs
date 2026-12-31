use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

fn stage(source: &Path, folder: &Path) -> io::Result<()> {
    let target = folder.join("ntgcalls.dll");
    // Do not replace a DLL already in use when rebuilding the client.
    if !target.exists() || fs::read(&target)? != fs::read(source)? {
        fs::create_dir_all(folder)?;
        fs::copy(source, &target)?;
    }
    Ok(())
}

fn main() -> io::Result<()> {
    println!("cargo:rustc-check-cfg=cfg(glibc_resolv_compat)");
    println!("cargo:rerun-if-env-changed=NTGCALLS_LIB_DIR");
    let windows = env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let dir = env::var_os("NTGCALLS_LIB_DIR")
        .map(PathBuf::from)
        .or_else(|| {
            (windows && env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("x86_64"))
                .then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("windows-x86_64"))
        });
    if let Some(dir) = dir {
        println!("cargo:rerun-if-changed={}", dir.display());
        println!("cargo:rustc-link-search=native={}", dir.display());
        if windows {
            let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
            let profile = out.ancestors().nth(3).expect("Cargo profile directory");
            let dll = dir.join("ntgcalls.dll");
            stage(&dll, profile)?;
            stage(&dll, &profile.join("deps"))?;
        }
    }
    println!("cargo:rustc-link-lib=dylib=ntgcalls");
    Ok(())
}
