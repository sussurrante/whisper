//! Where the model cache lives when the builder is not told: the environment, in the specification's
//! order. One test, because the process environment is shared by every test in a binary.
use std::path::PathBuf;
use sussurrante_whisper::{ErrorCategory, Whisper};

fn root() -> Result<PathBuf, sussurrante_whisper::Error> {
    Whisper::new().models().cache_root()
}

#[test]
fn the_cache_root_comes_from_the_builder_then_the_environment_in_order() {
    // SAFETY: this binary has one test, so nothing else reads or writes the environment.
    unsafe {
        std::env::set_var("HOME", "/home/someone");
        std::env::remove_var("XDG_CACHE_HOME");
        std::env::remove_var("SUSSURRANTE_WHISPER_CACHE");
    }
    assert_eq!(
        root().unwrap(),
        PathBuf::from("/home/someone/.cache/sussurrante-whisper")
    );
    unsafe { std::env::set_var("XDG_CACHE_HOME", "relative/dir") };
    assert_eq!(
        root().unwrap(),
        PathBuf::from("/home/someone/.cache/sussurrante-whisper"),
        "a relative XDG_CACHE_HOME is ignored"
    );
    unsafe { std::env::set_var("XDG_CACHE_HOME", "/xdg") };
    assert_eq!(root().unwrap(), PathBuf::from("/xdg/sussurrante-whisper"));
    unsafe { std::env::set_var("SUSSURRANTE_WHISPER_CACHE", "/the/root") };
    assert_eq!(root().unwrap(), PathBuf::from("/the/root"));
    let explicit = Whisper::builder().cache_root("/explicit").build();
    assert_eq!(
        explicit.models().cache_root().unwrap(),
        PathBuf::from("/explicit")
    );
    unsafe {
        std::env::remove_var("SUSSURRANTE_WHISPER_CACHE");
        std::env::remove_var("XDG_CACHE_HOME");
        std::env::remove_var("HOME");
    }
    assert_eq!(root().unwrap_err().category(), ErrorCategory::CacheUnusable);
}
