fn main() {
    // Produce a self-contained PE32+ DLL: no CRT startup, no default MSVC
    // libraries, and no DllMain entry point. The preferred base leaves room
    // for other system DLLs to load at their own preferred addresses.
    println!("cargo:rustc-link-arg=/NOENTRY");
    println!("cargo:rustc-link-arg=/NODEFAULTLIB");
    println!("cargo:rustc-link-arg=/BASE:0x180000000");
}
