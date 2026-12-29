//! Joins the client to the system: the window, the web view in it, and the icon beside the clock. `lib.rs` decides.
use std::borrow::Cow;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;

use client::{Door, Heard, PAGE, POLICY, Said, Start, Word, file, from_page, listen, may_open, start};
use ksni::blocking::TrayMethods;
use ksni::menu::StandardItem;
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tao::platform::unix::{WindowBuilderExtUnix, WindowExtUnix};
use tao::window::{Window, WindowBuilder};
use webkit2gtk::{HardwareAccelerationPolicy, SettingsExt, WebViewExt};
use wry::http::{Request, Response};
use wry::{NewWindowResponse, WebView, WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

type Fallible<T> = Result<T, Box<dyn std::error::Error>>;

/// All that the loop of the window hears.
#[derive(Debug)]
enum News {
    Word(Word),
    /// The page asks `pulsar`.
    Ask(String),
    Heard(Heard),
}

/// The icon beside the clock.
struct Icon {
    say: EventLoopProxy<News>,
}

impl ksni::Tray for Icon {
    fn id(&self) -> String {
        "pulsar".into()
    }
    fn title(&self) -> String {
        "Pulsar".into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![ksni::Icon { width: 48, height: 48, data: include_bytes!("../ui/calm.argb").to_vec() }]
    }
    fn activate(&mut self, _x: i32, _y: i32, _token: Option<String>) {
        let _ = self.say.send_event(News::Word(Word::Toggle));
    }
    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let item = |label: &str, word: Word| {
            let activate = Box::new(move |icon: &mut Self, _token: Option<String>| {
                let _ = icon.say.send_event(News::Word(word));
            });
            StandardItem { label: label.into(), activate, ..Default::default() }.into()
        };
        vec![item("Open or hide Pulsar", Word::Toggle), ksni::MenuItem::Separator, item("Quit", Word::Quit)]
    }
}

fn answer(request: &Request<Vec<u8>>) -> Response<Cow<'static, [u8]>> {
    let (status, kind, body) = match file(request.uri().path()) {
        Some((kind, body)) => (200, kind, body),
        None => (404, "text/plain", &b""[..]),
    };
    let made = Response::builder()
        .status(status)
        .header("content-type", kind)
        .header("content-security-policy", POLICY)
        .header("x-content-type-options", "nosniff")
        .body(Cow::Borrowed(body));
    made.unwrap_or_default()
}

fn view(window: &Window, say: EventLoopProxy<News>) -> Fallible<WebView> {
    let view = WebViewBuilder::new()
        .with_transparent(true)
        .with_incognito(true)
        .with_devtools(false)
        .with_custom_protocol("pulsar".into(), |_, request| answer(&request))
        .with_navigation_handler(|address| may_open(&address))
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_download_started_handler(|_, _| false)
        .with_ipc_handler(move |said| {
            let _ = match from_page(said.body()) {
                Some(Said::Word(word)) => say.send_event(News::Word(word)),
                Some(Said::Ask(line)) => say.send_event(News::Ask(line)),
                None => Ok(()),
            };
        })
        .build_gtk(window.default_vbox().ok_or("the window has no place for the page")?)?;
    let settings = view.webview().settings().ok_or("the web view has no settings")?;
    settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
    view.load_url(PAGE)?;
    Ok(view)
}

fn main() -> Fallible<()> {
    // `pulsar open` asks this first: without the web view of the system not even this line runs.
    if std::env::args().nth(1).as_deref() == Some("--check") {
        println!("pulsar-client");
        return Ok(());
    }
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).ok_or("this session has no folder for running programs")?;
    let Start::First(listener) = start(&folder)? else { return Ok(()) };
    let events = EventLoopBuilder::<News>::with_user_event().build();
    let say = events.create_proxy();
    let others = say.clone();
    std::thread::spawn(move || listen(&listener, |word| others.send_event(News::Word(word)).is_ok()));
    // The one that `pulsar install` keeps, and no other of that name on the way.
    let program = match std::env::var_os("PULSAR_HOME") {
        Some(state) => PathBuf::from(state),
        None => PathBuf::from(std::env::var_os("HOME").ok_or("this session has no home folder")?).join(".local/share/pulsar"),
    }
    .join("bin/pulsar");
    let answers = say.clone();
    let mut door = Door::new(program.clone(), move |heard| answers.send_event(News::Heard(heard)).is_ok());
    let window = WindowBuilder::new()
        .with_title("Pulsar")
        .with_inner_size(LogicalSize::new(380.0, 640.0))
        .with_resizable(false)
        .with_decorations(false)
        .with_transparent(true)
        .with_app_paintable(true)
        .build(&events)?;
    let view = view(&window, say.clone())?;
    // A desktop with no place for icons: the window minimizes, so that it is never lost.
    let icon = Icon { say }.spawn().ok();
    let mut shown = true;
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        let word = match event {
            Event::UserEvent(News::Word(word)) => word,
            Event::UserEvent(News::Ask(line)) => return door.ask(&line),
            Event::UserEvent(News::Heard(heard)) => {
                let answer = match &heard {
                    Heard::Answer(json) => json,
                    Heard::Gone => "null",
                };
                let _ = view.evaluate_script(&format!("heard({answer})"));
                return;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => Word::Hide,
            _ => return,
        };
        shown = match word {
            Word::Toggle => !shown,
            Word::Show => true,
            Word::Hide => false,
            Word::Drag => return drop(window.drag_window()),
            Word::Renew => return door.renew(),
            Word::Again => {
                // This process becomes the start of the new one, so its lock is free then. After a fault this window goes on.
                door.renew();
                let _ = Command::new(&program).arg("open").exec();
                return;
            }
            Word::Quit => {
                *flow = ControlFlow::Exit;
                return;
            }
        };
        if shown {
            window.set_visible(true);
            window.set_minimized(false);
            window.set_focus();
            let _ = view.evaluate_script("shown()");
        } else if icon.is_some() {
            window.set_visible(false);
        } else {
            window.set_minimized(true);
        }
    });
}
