//! Puts the icon and version details into the executable.

const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
</assembly>"#;

#[allow(clippy::print_stdout)] // how build scripts talk to Cargo
fn main() {
    println!("cargo:rerun-if-changed=../../assets/deskpilot.ico");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon_with_id("../../assets/deskpilot.ico", "1")
        .set("ProductName", "DeskPilot")
        .set("FileDescription", "DeskPilot")
        // The current look of Windows' own controls, which the hint in the
        // bar's field needs.
        .set_manifest(MANIFEST);
    if let Err(e) = resource.compile() {
        // The program works without them; the tray then shows a plain icon.
        println!("cargo:warning=no icon in the executable: {e}");
    }
}
