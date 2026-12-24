fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    // What Windows 7 has no DLL or function for, src/win7.rs stands in for.
    for dll in [
        "api-ms-win-core-winrt-error-l1-1-0.dll",
        "api-ms-win-core-winrt-l1-1-0.dll",
        "api-ms-win-shcore-scaling-l1-1-1.dll",
        "combase.dll",
        "dcomp.dll",
        "icuuc.dll",
        "user32.dll",
    ] {
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:{dll}");
    }
    println!("cargo::rustc-link-arg-bins=delayimp.lib");
}
