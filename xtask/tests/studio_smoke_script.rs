//! scripts/studio-smoke.sh --prepare-only against a throwaway repository with stub npm and npx: the
//! frontend is copied outside the repository, `npm ci` runs only when package-lock.json changed, and
//! nothing is written into the repository's studio/web.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ahornblatt_test::{TestDir, write_script};

struct Fixture {
    _scratch: TestDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let scratch = TestDir::new("studio-smoke-test");
        let root = scratch.path().to_path_buf();
        let web = root.join("repo/studio/web");
        fs::create_dir_all(web.join("app")).unwrap();
        fs::write(web.join("app/page.tsx"), "export default 1;\n").unwrap();
        fs::write(web.join("package.json"), "{}\n").unwrap();
        fs::write(web.join("package-lock.json"), "lock-1\n").unwrap();
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/studio-smoke.sh");
        fs::create_dir_all(root.join("repo/scripts")).unwrap();
        fs::copy(script, root.join("repo/scripts/studio-smoke.sh")).unwrap();
        fs::create_dir_all(root.join("bin")).unwrap();
        // Stub npm: records the call and fakes the installed playwright package.
        write_script(
            root.join("bin/npm"),
            "#!/bin/sh\necho \"npm $* NODE_ENV=[$NODE_ENV]\" >> \"$STUB_LOG\"\nmkdir -p node_modules/playwright\n",
        );
        write_script(
            root.join("bin/npx"),
            "#!/bin/sh\necho \"npx $*\" >> \"$STUB_LOG\"\nmkdir -p \"$PLAYWRIGHT_BROWSERS_PATH/chromium-1\"\n",
        );
        Fixture {
            _scratch: scratch,
            root,
        }
    }

    fn prepare(&self) {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let out = Command::new("bash")
            .arg(self.root.join("repo/scripts/studio-smoke.sh"))
            .arg("--prepare-only")
            .env("HOME", self.root.join("home"))
            .env("PATH", path)
            .env("NODE_ENV", "production")
            .env("STUDIO_SMOKE_WORK", self.root.join("work"))
            .env("PLAYWRIGHT_BROWSERS_PATH", self.root.join("browsers"))
            .env("STUB_LOG", self.root.join("stub.log"))
            .env_remove("STUDIO_WEB_DIR")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    fn stub_log(&self) -> String {
        fs::read_to_string(self.root.join("stub.log")).unwrap_or_default()
    }
}

#[test]
fn installs_in_a_private_copy_only_when_the_lock_changed() {
    let f = Fixture::new();
    f.prepare();
    assert!(f.root.join("work/app/page.tsx").is_file());
    assert!(!f.root.join("repo/studio/web/node_modules").exists());
    let log = f.stub_log();
    assert_eq!(log.matches("npm ci --include=dev").count(), 1, "{log}");
    assert!(log.contains("NODE_ENV=[]"), "NODE_ENV must be unset: {log}");
    assert!(log.contains("npx playwright install chromium"), "{log}");

    f.prepare();
    assert_eq!(
        f.stub_log().matches("npm ci").count(),
        1,
        "no second install"
    );
    assert_eq!(f.stub_log().matches("playwright install").count(), 1);

    fs::write(f.root.join("repo/studio/web/package-lock.json"), "lock-2\n").unwrap();
    f.prepare();
    assert_eq!(
        f.stub_log().matches("npm ci").count(),
        2,
        "{}",
        f.stub_log()
    );
}
