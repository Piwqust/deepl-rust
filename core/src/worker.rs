//! Network work happens on its own thread, so the windows and the keyboard never wait for it.
//! Newer text makes older text stale: of several queued translations only the newest is sent,
//! which also saves the account's characters.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::account::{Account, Error, Info};
use crate::deepl::{DocumentStatus, WriteMode};
use crate::net::http::Http;

pub enum Job {
    Connect,
    SignIn { attempt: u64 },
    SignOut,
    /// Opens the connection ahead of a translation, if it has been idle.
    Warm,
    Translate { id: u64, text: String, choice: String, source: String, pair: (String, String), formality: String },
    Write { id: u64, mode: WriteMode, text: String, lang: String, style: String, tone: String },
    /// save: where the translation goes; None puts it beside the original.
    Document { id: u64, path: PathBuf, target: String, formality: String, save: Save },
    /// The same, but always through DeepL's document translation, even for a picture or a text
    /// file. It spends the plan's file allowance, so it is only sent when the owner asks for it.
    DocumentByDeepl { id: u64, path: PathBuf, target: String, formality: String, save: Save },
}

#[derive(Debug, Clone)]
pub enum DocState {
    Uploading,
    Working { label: String, seconds_left: Option<u64> },
    Downloading,
    Done { path: PathBuf },
    Failed(String),
}

pub enum Event {
    Connected(Info),
    ConnectFailed { message: String, need_sign_in: bool },
    SignedIn,
    SignInFailed { attempt: u64, message: String },
    SignedOut,
    Translated { id: u64, text: String, detected: Option<String>, target: String, millis: u64, ignored: Vec<String> },
    Written { id: u64, text: String, detected: Option<String>, millis: u64 },
    Failed { id: u64, message: String, need_sign_in: bool },
    Document { id: u64, state: DocState },
    /// A picture or a text file was translated as text: what was read and what it became. Sent
    /// just before its `Document` event with `Done`.
    FileText { id: u64, source: String, text: String },
    /// A queued translation or rewrite was dropped for a newer one. The newer one may belong to
    /// another window, so a window still waiting for this id asks again.
    Superseded { id: u64 },
}

pub type Emit = Arc<dyn Fn(Event) + Send + Sync>;

/// Where a translated file is saved.
#[derive(Debug, Clone)]
pub enum Save {
    Beside,
    Folder(PathBuf),
    Exact(PathBuf),
}

pub struct Worker {
    jobs: Sender<Job>,
    /// The newest sign-in attempt the owner gave up on.
    pub cancelled: Arc<AtomicU64>,
}

impl Worker {
    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

const WARM_AFTER: Duration = Duration::from_secs(40);

pub fn start(account: Account, emit: Emit, open: impl Fn(&str) + Send + 'static) -> Worker {
    let (sender, receiver) = channel::<Job>();
    let cancelled = Arc::new(AtomicU64::new(0));
    let flag = cancelled.clone();
    let account = Arc::new(Mutex::new(account));
    std::thread::Builder::new()
        .name("network".into())
        .spawn(move || {
            let mut last_used: Option<Instant> = None;
            while let Ok(first) = receiver.recv() {
                let mut jobs = vec![first];
                jobs.extend(receiver.try_iter());
                let newest_translate = jobs.iter().rposition(|j| matches!(j, Job::Translate { .. }));
                let newest_write = jobs.iter().rposition(|j| matches!(j, Job::Write { .. }));
                let real_work = newest_translate.is_some() || newest_write.is_some();
                for (index, job) in jobs.into_iter().enumerate() {
                    let skip = match &job {
                        Job::Translate { .. } => Some(index) != newest_translate,
                        Job::Write { .. } => Some(index) != newest_write,
                        // A translation in the same batch warms the connection by itself.
                        Job::Warm => real_work || last_used.is_some_and(|t| t.elapsed() < WARM_AFTER),
                        _ => false,
                    };
                    if skip {
                        if let Job::Translate { id, .. } | Job::Write { id, .. } = &job {
                            emit(Event::Superseded { id: *id });
                        }
                        continue;
                    }
                    if matches!(job, Job::Document { .. } | Job::DocumentByDeepl { .. }) {
                        spawn_document(account.clone(), emit.clone(), job);
                        continue;
                    }
                    let mut guard = match account.lock() {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    handle(&mut guard, job, &flag, &emit, &open);
                    last_used = Some(Instant::now());
                }
            }
        })
        .expect("the network thread starts");
    Worker { jobs: sender, cancelled }
}

fn handle(account: &mut Account, job: Job, cancelled: &AtomicU64, emit: &Emit, open: &impl Fn(&str)) {
    match job {
        Job::Connect => connect(account, emit),
        Job::Warm => {
            if account.is_signed_in() {
                let started = Instant::now();
                let result = account.ping();
                account.store.log(&format!("connection warmed in {} ms: {}", started.elapsed().as_millis(), result.is_ok()));
            }
        }
        Job::SignIn { attempt } => {
            let given_up = || cancelled.load(Ordering::SeqCst) >= attempt;
            if given_up() {
                return;
            }
            match account.sign_in(open, &given_up) {
                Ok(()) => {
                    emit(Event::SignedIn);
                    connect(account, emit);
                }
                Err(error) => {
                    if !matches!(error, Error::Cancelled) {
                        account.store.log(&format!("sign-in failed: {}", error.message()));
                    }
                    emit(Event::SignInFailed { attempt, message: error.message() });
                }
            }
        }
        Job::SignOut => {
            account.sign_out();
            emit(Event::SignedOut);
        }
        Job::Translate { id, text, choice, source, pair, formality } => {
            let started = Instant::now();
            match account.translate(&text, &choice, &source, (&pair.0, &pair.1), &formality) {
                Ok(done) => {
                    let millis = started.elapsed().as_millis() as u64;
                    account.store.log(&format!("translated {} characters into {} in {millis} ms",
                        text.chars().count(), done.target));
                    emit(Event::Translated {
                        id,
                        text: done.translation.text,
                        detected: done.translation.detected,
                        target: done.target,
                        millis,
                        ignored: done.translation.ignored,
                    });
                }
                Err(error) => fail(account, emit, id, "translation", error),
            }
        }
        Job::Write { id, mode, text, lang, style, tone } => {
            let started = Instant::now();
            match account.write(mode, &text, &lang, &style, &tone) {
                Ok(done) => {
                    let millis = started.elapsed().as_millis() as u64;
                    account.store.log(&format!("{mode:?} of {} characters in {millis} ms", text.chars().count()));
                    emit(Event::Written { id, text: done.text, detected: done.detected, millis });
                }
                Err(error) => fail(account, emit, id, "write", error),
            }
        }
        Job::Document { .. } | Job::DocumentByDeepl { .. } => {}
    }
}

fn fail(account: &Account, emit: &Emit, id: u64, what: &str, error: Error) {
    account.store.log(&format!("{what} failed: {}", error.message()));
    emit(Event::Failed { id, message: error.message(), need_sign_in: error.needs_sign_in() });
}

fn connect(account: &mut Account, emit: &Emit) {
    let started = Instant::now();
    match account.connect() {
        Ok(info) => {
            account.store.log(&format!("connected in {} ms; pro: {}; targets: {}",
                started.elapsed().as_millis(), info.pro, info.targets.len()));
            emit(Event::Connected(info));
        }
        Err(error) => {
            account.store.log(&format!("connection failed: {}", error.message()));
            emit(Event::ConnectFailed { message: error.message(), need_sign_in: error.needs_sign_in() });
        }
    }
}

/// A file goes on its own thread: uploads and the wait for DeepL take long, and translations
/// must not queue behind them. The account is locked only for each short call.
fn spawn_document(account: Arc<Mutex<Account>>, emit: Emit, job: Job) {
    let (id, path, target, formality, save, by_deepl) = match job {
        Job::Document { id, path, target, formality, save } => (id, path, target, formality, save, false),
        Job::DocumentByDeepl { id, path, target, formality, save } => (id, path, target, formality, save, true),
        _ => return,
    };
    let _ = std::thread::Builder::new().name("document".into()).spawn(move || {
        let state = run_document(&account, &emit, id, &path, &target, &formality, &save, by_deepl)
            .unwrap_or_else(DocState::Failed);
        if let (DocState::Failed(message), Ok(guard)) = (&state, account.lock()) {
            guard.store.log(&format!("document failed: {message}"));
        }
        emit(Event::Document { id, state });
    });
}

#[allow(clippy::too_many_arguments)]
fn run_document(account: &Mutex<Account>, emit: &Emit, id: u64, path: &std::path::Path, target: &str, formality: &str, save: &Save, by_deepl: bool)
    -> Result<DocState, String> {
    let lock = || account.lock().map_err(|_| "внутренняя ошибка".to_string());
    let name = path.file_name().and_then(|n| n.to_str()).ok_or("у файла нет имени")?.to_string();
    let size = std::fs::metadata(path).map_err(|e| format!("файл не найден: {e}"))?.len();
    // Pictures and plain text never go to DeepL's document translation: it bills every file as
    // tens of thousands of characters and soon runs out on a free plan. Their text is read here
    // and translated as text, which counts only the characters there are.
    if !by_deepl && (crate::sys::shell::is_image(path) || crate::sys::shell::is_text_file(path)) {
        return run_as_text(account, emit, id, path, target, formality, save);
    }
    if size > 30 * 1024 * 1024 {
        return Err("файл больше 30 МБ".into());
    }
    emit(Event::Document { id, state: DocState::Uploading });
    let start = lock()?.upload_start(&name, target, formality).map_err(|e| e.message())?;
    let http = Http::new()?;
    let mut response = http.put_file(&start.upload_url, "files", path)?;
    if response.status >= 300 {
        let body = response.text().unwrap_or_default();
        return Err(upload_refused(response.status, &body));
    }
    let started = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(1500));
        let status = lock()?.document_status(&start.session).map_err(|e| e.message())?;
        match status {
            DocumentStatus::Done { .. } => break,
            DocumentStatus::Failed(message) => return Err(message),
            DocumentStatus::Working { label, seconds_left } => {
                emit(Event::Document { id, state: DocState::Working { label, seconds_left } });
            }
        }
        if started.elapsed() > Duration::from_secs(20 * 60) {
            return Err("DeepL переводит файл слишком долго".into());
        }
    }
    emit(Event::Document { id, state: DocState::Downloading });
    let links = lock()?.document_links(&start.session).map_err(|e| e.message())?;
    let output = match save {
        Save::Beside => output_path(path, target, None),
        Save::Folder(dir) => output_path(path, target, Some(dir)),
        Save::Exact(file) => file.clone(),
    };
    http.download(&links[0], &output)?;
    if let Ok(guard) = account.lock() {
        guard.store.log(&format!("document of {size} bytes translated into {target} in {} s", started.elapsed().as_secs()));
    }
    Ok(DocState::Done { path: output })
}

/// What a picture whose text Windows could not read fails with; the window offers DeepL then.
pub const NO_TEXT_IN_PICTURE: &str = "Windows не нашла текст на изображении: декоративные шрифты и надписи с эффектами она не читает.";

/// A picture (its text read by Windows) or a plain text file, translated as text and saved beside
/// it as "<name> (RU).txt".
fn run_as_text(account: &Mutex<Account>, emit: &Emit, id: u64, path: &std::path::Path, target: &str, formality: &str, save: &Save)
    -> Result<DocState, String> {
    let lock = || account.lock().map_err(|_| "внутренняя ошибка".to_string());
    let image = crate::sys::shell::is_image(path);
    let started = Instant::now();
    let source = if image {
        emit(Event::Document { id, state: DocState::Working { label: "Распознаю текст на изображении".into(), seconds_left: None } });
        crate::sys::ocr::recognize_file(path)?
    } else {
        read_text_file(path)?
    };
    if source.trim().is_empty() {
        return Err(if image { NO_TEXT_IN_PICTURE } else { "В файле нет текста." }.into());
    }
    emit(Event::Document { id, state: DocState::Working { label: "Перевожу".into(), seconds_left: None } });
    let done = lock()?.translate(&source, target, "auto", ("", ""), formality).map_err(|e| e.message())?;
    let text = done.translation.text;
    let file = path.with_extension("txt");
    let output = match save {
        Save::Beside => output_path(&file, target, None),
        Save::Folder(dir) => output_path(&file, target, Some(dir)),
        Save::Exact(chosen) => chosen.clone(),
    };
    std::fs::write(&output, text.as_bytes()).map_err(|e| format!("перевод не сохранён: {e}"))?;
    if let Ok(guard) = account.lock() {
        guard.store.log(&format!("{} of {} characters translated as text into {target} in {} ms",
            if image { "picture" } else { "text file" }, source.chars().count(), started.elapsed().as_millis()));
    }
    emit(Event::FileText { id, source, text });
    Ok(DocState::Done { path: output })
}

/// A text file in UTF-8 or UTF-16 (with its byte order mark), as Notepad saves them.
fn read_text_file(path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("файл не читается: {e}"))?;
    let utf16 = |little: bool| {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| if little { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        String::from_utf16_lossy(&units)
    };
    Ok(match bytes.as_slice() {
        [0xFF, 0xFE, ..] => utf16(true),
        [0xFE, 0xFF, ..] => utf16(false),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// What a refused upload means, in words: DeepL answers with a status and a short English line.
pub fn upload_refused(status: u16, body: &str) -> String {
    let lower = body.to_lowercase();
    match status {
        402 | 456 => "Лимит тарифа DeepL на перевод файлов исчерпан. Он обновится в новом расчётном периоде; \
                      остаток виден в аккаунте DeepL. Перевод текста при этом работает."
            .into(),
        _ if lower.contains("quota") || lower.contains("limit reached") => "Лимит тарифа DeepL исчерпан. Остаток виден в аккаунте DeepL.".into(),
        429 => "DeepL просит подождать: слишком много запросов. Попробуйте через минуту.".into(),
        413 => "Файл слишком большой для DeepL.".into(),
        400 | 415 => "DeepL не переводит файлы такого вида.".into(),
        401 | 403 => "DeepL не пустил файл: войдите в аккаунт заново.".into(),
        _ => {
            let detail: String = body.chars().take(120).collect();
            format!("DeepL не принял файл (код {status}). {detail}").trim_end().to_string()
        }
    }
}

/// "report.docx" into German becomes "report (DE).docx" beside it, never over another file.
pub fn output_path(path: &std::path::Path, target: &str, folder: Option<&std::path::Path>) -> PathBuf {
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("file");
    let extension = path.extension().and_then(|e| e.to_str()).map(|e| format!(".{e}")).unwrap_or_default();
    let dir = folder.map(PathBuf::from).or_else(|| path.parent().map(PathBuf::from)).unwrap_or_default();
    let mut candidate = dir.join(format!("{stem} ({target}){extension}"));
    let mut n = 2;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({target}) {n}{extension}"));
        n += 1;
    }
    candidate
}

#[cfg(test)]
mod tests {
    use super::{output_path, read_text_file, upload_refused};
    use std::path::Path;

    #[test]
    fn quota_refusal_is_explained() {
        let message = upload_refused(402, r#"{"error":"Character/quota limit reached."}"#);
        assert!(message.contains("Лимит"), "{message}");
        assert!(!message.contains("402"));
        assert!(upload_refused(500, "boom").contains("код 500"));
    }

    #[test]
    fn text_files_in_utf8_and_utf16() {
        let dir = std::env::temp_dir().join(format!("deepl-rust-text-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let utf8 = dir.join("a.txt");
        std::fs::write(&utf8, [&[0xEF, 0xBB, 0xBF][..], "Привет".as_bytes()].concat()).unwrap();
        assert_eq!(read_text_file(&utf8).unwrap(), "Привет");
        let utf16 = dir.join("b.txt");
        let mut bytes = vec![0xFF, 0xFE];
        bytes.extend("Hi".encode_utf16().flat_map(|u| u.to_le_bytes()));
        std::fs::write(&utf16, bytes).unwrap();
        assert_eq!(read_text_file(&utf16).unwrap(), "Hi");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_names() {
        assert_eq!(output_path(Path::new("C:\\nowhere-deepl-rust\\report.docx"), "DE", None),
            Path::new("C:\\nowhere-deepl-rust\\report (DE).docx"));
        assert_eq!(output_path(Path::new("C:\\nowhere-deepl-rust\\README"), "RU", Some(Path::new("C:\\nowhere-deepl-rust"))),
            Path::new("C:\\nowhere-deepl-rust\\README (RU)"));
    }
}
