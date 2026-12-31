use crate::assets::{shell_module, SHELL_MODULES};
use crate::endpoint::{EndpointError, EndpointPaths, PageOrigin};
use crate::features::{Availability, WebFeatures};
use crate::labels::REQUIRED_LABELS;
use crate::layout::{LayoutMode, WIDE_LAYOUT_MIN_WIDTH_PX};
use crate::shell::{
    escape_html, render_shell, IconLink, IconRel, ShellError, ShellOptions, StylingPath,
    DAISYUI_CDN_STYLESHEET, TAILWIND_BROWSER_CDN_SCRIPT,
};
use skeleton_core::protocol::{Direction, EventType};
use skeleton_core::{NamePolicy, Realm, SessionId};
use std::collections::BTreeSet;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn paths() -> Result<EndpointPaths, EndpointError> {
    EndpointPaths::new("/api/events", "/api/sessions/{session}/events")
}

fn options() -> Result<ShellOptions, EndpointError> {
    Ok(ShellOptions::new("Product", Realm::HostedWeb, paths()?))
}

fn module(name: &str) -> &'static str {
    shell_module(name).map_or("", |asset| asset.body())
}

#[test]
fn origins_map_http_to_ws_and_https_to_wss_with_the_same_authority() -> TestResult {
    let cases = [
        ("http://127.0.0.1:8787", "ws://127.0.0.1:8787"),
        ("http://192.168.1.42:8787", "ws://192.168.1.42:8787"),
        ("https://example.test", "wss://example.test"),
        ("https://[::1]:8443", "wss://[::1]:8443"),
    ];
    for (origin, websocket) in cases {
        let parsed = PageOrigin::parse(origin)?;
        assert_eq!(parsed.http_base(), origin);
        assert_eq!(parsed.websocket_base(), websocket);
        assert_eq!(
            parsed.websocket_url("/api/events")?,
            format!("{websocket}/api/events")
        );
        assert_eq!(parsed.http_url("/healthz")?, format!("{origin}/healthz"));
    }
    Ok(())
}

#[test]
fn origins_and_paths_that_could_redirect_requests_are_rejected() -> TestResult {
    for origin in ["null", "file://", "ftp://example.test", "ws://example.test"] {
        assert_eq!(
            PageOrigin::parse(origin),
            Err(EndpointError::UnsupportedScheme),
            "{origin}"
        );
    }
    for origin in [
        "http://",
        "https://example.test/",
        "https://example.test/path",
        "https://user@example.test",
        "https://example.test?x",
        "https://exa mple.test",
    ] {
        assert_eq!(
            PageOrigin::parse(origin),
            Err(EndpointError::InvalidAuthority),
            "{origin}"
        );
    }
    let origin = PageOrigin::parse("https://example.test")?;
    for path in [
        "api/events",
        "//other.test/api",
        "https://other.test/",
        "/\\x",
    ] {
        assert_eq!(
            origin.websocket_url(path),
            Err(EndpointError::NotRootRelative)
        );
    }
    Ok(())
}

#[test]
fn endpoint_paths_require_root_relative_routes_and_one_session_placeholder() -> TestResult {
    let session = SessionId::parse("ses_000102030405060708090a0b0c0d0e0f")?;
    assert_eq!(
        paths()?.session_events(&session),
        "/api/sessions/ses_000102030405060708090a0b0c0d0e0f/events"
    );
    assert_eq!(
        EndpointPaths::new("https://host/api/events", "/api/sessions/{session}/events"),
        Err(EndpointError::NotRootRelative)
    );
    assert_eq!(
        EndpointPaths::new("/api/events", "/api/sessions/events"),
        Err(EndpointError::MissingSessionPlaceholder)
    );
    assert_eq!(
        EndpointPaths::new("/api/events", "/{session}/{session}"),
        Err(EndpointError::MissingSessionPlaceholder)
    );
    Ok(())
}

#[test]
fn layout_collapses_participants_below_the_wide_breakpoint() {
    assert_eq!(
        LayoutMode::for_width(WIDE_LAYOUT_MIN_WIDTH_PX),
        LayoutMode::Wide
    );
    assert_eq!(
        LayoutMode::for_width(WIDE_LAYOUT_MIN_WIDTH_PX - 1),
        LayoutMode::Narrow
    );
    assert_eq!(LayoutMode::for_width(0), LayoutMode::Narrow);
    assert!(LayoutMode::Narrow.participants_collapsible());
    assert!(!LayoutMode::Wide.participants_collapsible());
}

#[test]
fn shell_shows_every_required_label_and_semantic_region() -> TestResult {
    let page = render_shell(&options()?)?;
    for label in REQUIRED_LABELS {
        assert!(
            page.contains(&format!(">{label}<")),
            "missing label {label}"
        );
    }
    for fragment in [
        "<html lang=\"en\">",
        "<header",
        "<main id=\"main\"",
        "id=\"chat-log\" class=\"lc-chat-log bg-base-200\" role=\"log\"",
        "<aside id=\"participants-region\"",
        "role=\"status\" aria-live=\"polite\"",
        "role=\"alert\"",
        "<nav id=\"session-actions\" class=\"lc-actions\" aria-label=\"Session actions\">",
        "aria-controls=\"participants-region\"",
        "<label for=\"name-input\">Display name</label>",
        "<label for=\"pin-input\">PIN</label>",
        "<label for=\"composer-input\"",
        "<form id=\"composer\"",
        "<button type=\"submit\" class=\"btn btn-primary\">Send</button>",
        "id=\"game-panel\"",
        "Hosted web session",
        "data-realm=\"hosted_web\"",
        "data-events-path=\"/api/events\"",
        "data-session-events-path=\"/api/sessions/{session}/events\"",
        "Use this name",
        "Generate a new name",
        "Edit name",
    ] {
        assert!(page.contains(fragment), "missing {fragment}");
    }
    assert!(!page.contains("onrender.com"));
    assert!(!page.contains("localhost"));
    assert!(!page.contains("ws://"));
    Ok(())
}

#[test]
fn every_styling_path_emits_only_its_framework_tags_before_the_app_stylesheet() -> TestResult {
    let preferred = "<link href=\"https://cdn.jsdelivr.net/npm/daisyui@5.8.3/daisyui.css\" \
                     rel=\"stylesheet\" type=\"text/css\" \
                     integrity=\"sha384-eKV1g4TuJg6HKh6NpeD4nBYsDSSw7LCI34rU2Cw/GuaGpvg9T3yOBNIWqlTjGdKM\" \
                     crossorigin=\"anonymous\" />\n\
                     <script src=\"https://cdn.jsdelivr.net/npm/@tailwindcss/browser@4.3.5/dist/index.global.js\" \
                     integrity=\"sha384-t+qLIxS5zM/KF99/doWY+dxTsavdvgayaZt8A9ntLsUjEkiXzYl5M3Ij8zVFPL9j\" \
                     crossorigin=\"anonymous\"></script>\n";
    assert_eq!(StylingPath::DaisyUiTailwindCdn.head_tags(), preferred);
    assert_eq!(StylingPath::default(), StylingPath::DaisyUiTailwindCdn);
    for (styling, daisy, tailwind) in [
        (StylingPath::DaisyUiTailwindCdn, true, true),
        (StylingPath::TailwindCdn, false, true),
        (StylingPath::PlainCss, false, false),
    ] {
        let mut shell = options()?;
        shell.styling = styling;
        let page = render_shell(&shell)?;
        assert_eq!(page.contains(DAISYUI_CDN_STYLESHEET), daisy);
        assert_eq!(page.contains(TAILWIND_BROWSER_CDN_SCRIPT), tailwind);
        let stylesheet = page
            .find("href=\"/style.css\"")
            .ok_or("missing stylesheet")?;
        if let Some(cdn) = page.find(DAISYUI_CDN_STYLESHEET) {
            assert!(cdn < stylesheet, "the theme must load after daisyUI");
        }
        assert!(page.contains(&format!("data-styling=\"{}\"", styling.as_str())));
    }
    Ok(())
}

#[test]
fn application_text_is_escaped_and_urls_must_be_root_relative() -> TestResult {
    let mut shell = options()?;
    shell.product_name = "<script>alert(1)</script>".to_owned();
    shell.notice = Some("\"quoted\" & <b>".to_owned());
    let page = render_shell(&shell)?;
    assert!(!page.contains("<script>alert"));
    assert!(page.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(page.contains("&quot;quoted&quot; &amp; &lt;b&gt;"));
    assert_eq!(escape_html("a'b"), "a&#39;b");

    let mut absolute = options()?;
    absolute.stylesheet_href = "https://cdn.example/style.css".to_owned();
    assert_eq!(
        render_shell(&absolute),
        Err(ShellError::NotRootRelative {
            field: "stylesheet_href"
        })
    );
    let mut protocol_relative = options()?;
    protocol_relative.icons.push(IconLink {
        rel: IconRel::Icon,
        href: "//cdn.example/favicon.ico".to_owned(),
        media_type: None,
        sizes: None,
    });
    assert_eq!(
        render_shell(&protocol_relative),
        Err(ShellError::NotRootRelative { field: "icons" })
    );
    Ok(())
}

#[test]
fn icons_and_entry_module_are_linked_in_the_head() -> TestResult {
    let mut shell = options()?;
    shell.icons = vec![
        IconLink {
            rel: IconRel::Icon,
            href: "/favicon-32.svg".to_owned(),
            media_type: Some("image/svg+xml".to_owned()),
            sizes: Some("32x32".to_owned()),
        },
        IconLink {
            rel: IconRel::AppleTouchIcon,
            href: "/apple-touch-icon.png".to_owned(),
            media_type: None,
            sizes: None,
        },
    ];
    let page = render_shell(&shell)?;
    let head = page.split("</head>").next().unwrap_or_default();
    assert!(head.contains(
        "<link rel=\"icon\" href=\"/favicon-32.svg\" type=\"image/svg+xml\" sizes=\"32x32\" />"
    ));
    assert!(head.contains("<link rel=\"apple-touch-icon\" href=\"/apple-touch-icon.png\" />"));
    assert!(head.contains("<script type=\"module\" src=\"/assets/shell/start.js\"></script>"));

    shell.entry_module = Some("/app.js".to_owned());
    assert!(render_shell(&shell)?.contains("<script type=\"module\" src=\"/app.js\"></script>"));
    Ok(())
}

#[test]
fn optional_features_are_gated_but_remain_reachable() -> TestResult {
    let planned = render_shell(&options()?)?;
    assert!(planned.contains("data-feature-tic-tac-toe=\"planned\""));
    assert!(planned.contains("data-feature-file-transfer=\"planned\""));
    assert!(planned.contains(
        "id=\"action-game\" type=\"button\" class=\"btn btn-sm\" data-feature=\"tic-tac-toe\" aria-disabled=\"true\""
    ));
    assert!(planned.contains("data-feature=\"file-transfer\" aria-disabled=\"true\""));

    let mut shell = options()?;
    shell.features = WebFeatures {
        tic_tac_toe: Availability::Available,
        ..WebFeatures::PLANNED
    };
    let available = render_shell(&shell)?;
    assert!(available.contains("data-feature-tic-tac-toe=\"available\""));
    assert!(available.contains("data-feature=\"tic-tac-toe\">Tic-tac-toe</button>"));
    Ok(())
}

#[test]
fn the_game_panel_has_labelled_invitations_hint_and_board_regions() -> TestResult {
    let page = render_shell(&options()?)?;
    let panel = page
        .split("<section id=\"game-panel\"")
        .nth(1)
        .and_then(|rest| rest.split("<form id=\"composer\"").next())
        .ok_or("missing game panel")?;
    for fragment in [
        "aria-labelledby=\"game-heading\" hidden>",
        "<h3 id=\"game-heading\" class=\"font-semibold\" tabindex=\"-1\">Tic-tac-toe</h3>",
        "<p id=\"game-status\" aria-live=\"polite\"></p>",
        "<section id=\"game-invitations\" aria-labelledby=\"invitations-heading\" hidden>",
        "<ul id=\"invitation-list\" class=\"lc-list\"></ul>",
        "<p id=\"game-hint\"",
        "id=\"game-board\" class=\"lc-board\" role=\"group\" aria-label=\"Tic-tac-toe board\" hidden>",
        "<button id=\"close-game\" type=\"button\"",
    ] {
        assert!(panel.contains(fragment), "missing {fragment}");
    }
    // Chat stays its own labelled region, before the board in reading order.
    let chat = page.find("id=\"chat-region\"").ok_or("missing chat")?;
    let game = page.find("id=\"game-panel\"").ok_or("missing game")?;
    assert!(chat < game);
    Ok(())
}

#[test]
fn game_controls_send_commands_and_render_only_canonical_state() {
    let shell = module("shell.js");
    for wiring in [
        "commands.inviteTicTacToe(",
        "commands.acceptInvitation(",
        "commands.declineInvitation(",
        "commands.moveTicTacToe(",
        "\"#invitation-list\"",
        "\"#participant-list\"",
        "ArrowLeft",
    ] {
        assert!(shell.contains(wiring), "shell.js is missing {wiring}");
    }
    let render = module("render.js");
    for fragment in [
        "toggleAttribute(\"data-game-open\"",
        "\"aria-disabled\"",
        ", winning line",
        "Invite ${participant.displayName} to Tic-tac-toe",
    ] {
        assert!(render.contains(fragment), "render.js is missing {fragment}");
    }
    // The board never uses the native disabled property, so cells stay
    // focusable for review after a game ends.
    assert!(!render.contains("button.disabled"));
    let reducer = module("reducer.js");
    // Games and invitations that do not involve the local participant are
    // ignored, and errors carry their typed code.
    assert!(reducer.contains("function storeGame("));
    assert!(reducer.contains("export function errorText("));
}

#[test]
fn file_controls_require_consent_and_save_only_on_request() {
    let shell = module("shell.js");
    for wiring in [
        "commands.requestFile(",
        "commands.acceptFile(",
        "commands.rejectFile(",
        "commands.cancelFile(",
        "type: \"application/octet-stream\"",
        "URL.revokeObjectURL(",
    ] {
        assert!(shell.contains(wiring), "shell.js is missing {wiring}");
    }
    // Nothing clicks the save link or navigates to a received file.
    assert!(!shell.contains("save.click"));
    assert!(!shell.contains("window.open"));
    assert!(module("render.js").contains("save.download = transfer.fileName"));
    // The token or credential goes in the Authorization header.
    let transfers = module("transfers.js");
    assert!(transfers.contains("setRequestHeader(\"Authorization\", `Bearer ${bearer}`)"));
    assert!(transfers.contains("request.open(\"POST\", url)"));
}

#[test]
fn name_input_is_bounded_by_the_core_name_policy() -> TestResult {
    let mut shell = options()?;
    shell.name_policy = NamePolicy::new(40)?;
    let page = render_shell(&shell)?;
    assert!(page.contains("maxlength=\"40\""));
    assert!(page.contains("data-name-max-bytes=\"40\""));
    Ok(())
}

#[test]
fn the_reducer_names_every_server_event_in_the_catalog() {
    let source = module("reducer.js");
    for event in EventType::ALL {
        if event.direction() == Direction::ServerToClient {
            assert!(
                source.contains(&format!("\"{}\": ", event.as_str())),
                "reducer.js has no handler for {event}"
            );
        }
    }
}

#[test]
fn protocol_commands_use_only_client_events_from_the_catalog() {
    let commands: Vec<&str> = module("protocol.js")
        .split("command(\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .collect();
    assert!(commands.len() >= 12);
    for game_command in ["game.invite", "game.accept", "game.decline", "game.move"] {
        assert!(commands.contains(&game_command), "missing {game_command}");
    }
    for name in commands {
        let event = EventType::from_wire(name);
        assert_eq!(
            event.map(EventType::direction),
            Some(Direction::ClientToServer),
            "{name}"
        );
    }
}

#[test]
fn modules_import_only_shipped_modules_and_avoid_unsafe_or_fixed_host_code() {
    let names: BTreeSet<&str> = SHELL_MODULES.iter().map(|asset| asset.name()).collect();
    assert_eq!(names.len(), SHELL_MODULES.len());
    for asset in SHELL_MODULES {
        let source = asset.body();
        for line in source.lines().filter(|line| line.contains(" from \"")) {
            let target = line
                .split(" from \"./")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_default();
            assert!(names.contains(target), "{} imports {line}", asset.name());
        }
        for forbidden in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "eval(",
            "new Function",
            "localhost",
            "127.0.0.1",
            "onrender.com",
            "ws://",
            "wss://",
            "http://",
            "https://",
            "localStorage",
            "require(",
        ] {
            assert!(
                !source.contains(forbidden),
                "{} contains {forbidden}",
                asset.name()
            );
        }
        assert_eq!(asset.content_type(), "text/javascript; charset=utf-8");
    }
    assert!(shell_module("missing.js").is_none());
}

#[test]
fn endpoints_module_derives_websocket_urls_from_the_page_origin() {
    let source = module("endpoints.js");
    assert!(source.contains("httpBase.replace(/^http/, \"ws\")"));
    assert!(module("shell.js").contains("deriveEndpoints(window.location.origin"));
}
