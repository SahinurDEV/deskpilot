//! Puts the icon and version details into the executable.

#[allow(clippy::print_stdout)] // how build scripts talk to Cargo
fn main() {
    println!("cargo:rerun-if-changed=../../assets/deskpilot.ico");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon_with_id("../../assets/deskpilot.ico", "1")
        .set("ProductName", "DeskPilot")
        .set("FileDescription", "DeskPilot");
    if let Err(e) = resource.compile() {
        // The program works without them; the tray then shows a plain icon.
        println!("cargo:warning=no icon in the executable: {e}");
    }
}
