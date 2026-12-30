//! Symbol und Versionsangaben der Exe (Eigenschaften > Details, Task-Manager).

fn main() {
    println!("cargo:rerun-if-changed=assets/logo.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon_with_id("assets/logo.ico", "1");
    for (key, value) in [
        ("CompanyName", "Yipp und Yapp"),
        ("FileDescription", "World of Soulscraft Companion"),
        ("ProductName", "World of Soulscraft Companion"),
        ("OriginalFilename", "WorldOfSoulscraft-Companion.exe"),
    ] {
        res.set(key, value);
    }
    res.compile().expect("Windows-Ressourcen");
}
