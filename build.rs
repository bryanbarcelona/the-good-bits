use std::process::Command;

fn main() {
    let version = Command::new("git")
        .args(["describe", "--tags", "--match", "v*", "--dirty"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .trim()
                .trim_start_matches('v')
                .to_string()
        })
        // Before the first release there is no tag to name the version after.
        .unwrap_or_else(|| "0.0.0-dev".to_string());
    println!("cargo:rustc-env=GOODBITS_VERSION={version}");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs");
}
