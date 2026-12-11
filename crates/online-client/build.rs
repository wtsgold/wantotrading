fn main() {
    println!("cargo:rerun-if-changed=../app/assets/opentern.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../app/assets/opentern.ico")
        .set("ProductName", "wantotrading")
        .set("FileDescription", "wantotrading Online")
        .set("CompanyName", "wantotrading")
        .set("OriginalFilename", "wanto-online.exe")
        .compile()
        .expect("embed client icon and version");
}
