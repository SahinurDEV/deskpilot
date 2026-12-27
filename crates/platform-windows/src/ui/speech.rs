//! Listening to the user with the speech recognition that is part of
//! Windows, so that what they say appears in the bar and no other window
//! opens. Where Windows cannot do it, the caller opens voice typing instead.

use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use windows::Foundation::TypedEventHandler;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionResultGeneratedEventArgs as Settled,
    SpeechRecognitionHypothesisGeneratedEventArgs as Guess, SpeechRecognitionResultStatus,
    SpeechRecognitionScenario, SpeechRecognitionTopicConstraint, SpeechRecognizer,
};
use windows::core::{HSTRING, Ref};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Starting,
    Listening,
    /// Windows cannot listen here: no speech language or no microphone. Or
    /// it has stopped listening by itself.
    Failed,
    /// "Online speech recognition" is turned off in Windows' settings.
    NotAllowed,
}

/// What Windows answers while its speech privacy setting is off.
const NOT_ALLOWED: windows::core::HRESULT = windows::core::HRESULT(0x8004_5509_u32 as i32);

struct Heard {
    status: Status,
    /// What is settled.
    done: String,
    /// The sentence still being spoken, which may yet change.
    partial: String,
}

/// Listens until it is dropped.
pub struct Dictation {
    heard: Arc<Mutex<Heard>>,
    /// Dropping it ends the listening.
    _stop: Sender<()>,
}

fn lock(heard: &Mutex<Heard>) -> std::sync::MutexGuard<'_, Heard> {
    heard.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Dictation {
    pub fn start() -> Self {
        let heard = Arc::new(Mutex::new(Heard {
            status: Status::Starting,
            done: String::new(),
            partial: String::new(),
        }));
        let (stop, stopped) = channel::<()>();
        let shared = Arc::clone(&heard);
        // Starting takes a moment and must not hold up the windows.
        std::thread::spawn(move || {
            let recognizer = match listen(&shared) {
                Ok(recognizer) => recognizer,
                Err(error) => {
                    if std::env::var_os("DESKPILOT_SPEECH_DEBUG").is_some() {
                        eprintln!("speech: {error:?}");
                    }
                    lock(&shared).status = if error.code() == NOT_ALLOWED {
                        Status::NotAllowed
                    } else {
                        Status::Failed
                    };
                    return;
                }
            };
            lock(&shared).status = Status::Listening;
            // Returns when the other end is dropped.
            let _ = stopped.recv();
            if let Ok(session) = recognizer.ContinuousRecognitionSession() {
                let _ = session.CancelAsync().and_then(|stop| stop.join());
            }
            let _ = recognizer.Close();
        });
        Self { heard, _stop: stop }
    }

    pub fn status(&self) -> Status {
        lock(&self.heard).status
    }

    /// Everything heard so far.
    pub fn text(&self) -> String {
        let heard = lock(&self.heard);
        join(&heard.done, &heard.partial)
    }
}

fn join(done: &str, partial: &str) -> String {
    match (done.trim(), partial.trim()) {
        (done, "") => done.to_owned(),
        ("", partial) => partial.to_owned(),
        (done, partial) => format!("{done} {partial}"),
    }
}

fn listen(heard: &Arc<Mutex<Heard>>) -> windows::core::Result<SpeechRecognizer> {
    let recognizer = SpeechRecognizer::new()?;
    let dictation = SpeechRecognitionTopicConstraint::Create(
        SpeechRecognitionScenario::Dictation,
        &HSTRING::from("dictation"),
    )?;
    recognizer.Constraints()?.Append(&dictation)?;
    let compiled = recognizer.CompileConstraintsAsync()?.join()?;
    if compiled.Status()? != SpeechRecognitionResultStatus::Success {
        return Err(windows::core::Error::new(
            windows::core::HRESULT(compiled.Status()?.0),
            "the dictation grammar did not compile",
        ));
    }
    let shared = Arc::clone(heard);
    recognizer.HypothesisGenerated(&TypedEventHandler::new(move |_, args: Ref<'_, Guess>| {
        if let Some(args) = args.as_ref() {
            lock(&shared).partial = args.Hypothesis()?.Text()?.to_string_lossy();
        }
        Ok(())
    }))?;
    let session = recognizer.ContinuousRecognitionSession()?;
    let shared = Arc::clone(heard);
    session.ResultGenerated(&TypedEventHandler::new(move |_, args: Ref<'_, Settled>| {
        if let Some(args) = args.as_ref() {
            let text = args.Result()?.Text()?.to_string_lossy();
            let mut heard = lock(&shared);
            heard.done = join(&heard.done, &text);
            heard.partial.clear();
        }
        Ok(())
    }))?;
    // The session ends by itself after a long silence, or when Windows
    // loses the microphone.
    let shared = Arc::clone(heard);
    session.Completed(&TypedEventHandler::new(move |_, _| {
        lock(&shared).status = Status::Failed;
        Ok(())
    }))?;
    session.StartAsync()?.join()?;
    Ok(recognizer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_heard_is_joined_with_one_space() {
        assert_eq!(join("", ""), "");
        assert_eq!(join("open notepad", ""), "open notepad");
        assert_eq!(join("", " and type"), "and type");
        assert_eq!(join("open notepad ", " and type"), "open notepad and type");
    }

    /// Needs a microphone and Windows' permission to listen, so it is run by
    /// hand: `cargo test -p dp-platform-windows speech -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a microphone"]
    fn windows_starts_listening_on_this_pc() {
        let dictation = Dictation::start();
        for _ in 0..100 {
            if dictation.status() != Status::Starting {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        println!("status {:?}", dictation.status());
        std::thread::sleep(std::time::Duration::from_secs(3));
        println!(
            "status {:?}, heard {:?}",
            dictation.status(),
            dictation.text()
        );
        assert_eq!(dictation.status(), Status::Listening);
    }
}
