fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=Hifz.ico");
        winresource::WindowsResource::new()
            .set_icon("Hifz.ico")
            .set("ProductName", "Hifz")
            .set("FileDescription", "Hifz · حفظ")
            .compile()
            .expect("Windows icon");
    }
}
