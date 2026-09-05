//! Reproducer for the `cosmic_corner_radius_toplevel_v1` `radius_too_large` storm that
//! wedged cosmic-panel on 2026-09-05 (20,029 protocol errors per minute; the panel left
//! alive at 100% CPU and never rendering again).
//!
//! Validates against cosmic-comp `caf4af5c`, where `src/wayland/protocols/corner_radius.rs`
//! is byte-identical to `pop-os/cosmic-comp` master. See `bisect-ledger.txt` and upstream
//! PR #2638, which established that this compositor behaviour is *intentional*: the
//! offending party is a client that fails to submit a new radius in the same commit that
//! acks a smaller configure. This program is that badly-behaved client, on purpose.
//!
//! Sequence, exactly as upstream describes the failure:
//!   1. map an xdg_toplevel with window geometry 400x400
//!   2. set a corner radius of 20 - legal, the hook permits half the smaller dimension (200)
//!   3. shrink window geometry to 30x30 WITHOUT re-setting the radius
//!   4. commit
//!
//! `xdg_radius_hook` then re-validates the still-pending radius (20) against the new
//! geometry (half of 30 = 15), decides 20 > 15, and posts a fatal protocol error.
//!
//!   RED   (exit 0) - protocol error received  => mechanism reproduced
//!   GREEN (exit 1) - no protocol error        => mechanism is NOT as understood
//!
//! Run via `./run.sh`, which starts its own nested cosmic-comp. Never point this at a
//! live session: it deliberately provokes a fatal protocol error.

use cosmic_protocols::corner_radius::v1::client::{
    cosmic_corner_radius_manager_v1::CosmicCornerRadiusManagerV1,
    cosmic_corner_radius_toplevel_v1::CosmicCornerRadiusToplevelV1,
};
use wayland_client::{
    delegate_noop,
    protocol::{wl_compositor::WlCompositor, wl_registry, wl_surface::WlSurface},
    Connection, Dispatch, QueueHandle,
};
use wayland_protocols::xdg::shell::client::{
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::XdgToplevel,
    xdg_wm_base::{self, XdgWmBase},
};

/// Geometry the radius is legal at.
const BIG: i32 = 400;
/// Geometry the radius is illegal at (hook allows half the smaller dimension = 15).
const SMALL: i32 = 30;
const RADIUS: u32 = 20;

#[derive(Default)]
struct App {
    compositor: Option<WlCompositor>,
    wm_base: Option<XdgWmBase>,
    radius_mgr: Option<CosmicCornerRadiusManagerV1>,
    configures: u32,
}

impl Dispatch<wl_registry::WlRegistry, ()> for App {
    fn event(
        state: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        else {
            return;
        };
        match interface.as_str() {
            "wl_compositor" => {
                state.compositor =
                    Some(registry.bind::<WlCompositor, _, _>(name, version.min(4), qh, ()));
            }
            "xdg_wm_base" => {
                state.wm_base =
                    Some(registry.bind::<XdgWmBase, _, _>(name, version.min(3), qh, ()));
            }
            "cosmic_corner_radius_manager_v1" => {
                // Bind v1 so we can use the v1 `get_corner_radius(xdg_toplevel)` request,
                // which is the path that installs the toplevel pre-commit hook.
                state.radius_mgr =
                    Some(registry.bind::<CosmicCornerRadiusManagerV1, _, _>(name, 1, qh, ()));
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgWmBase, ()> for App {
    fn event(
        _: &mut Self,
        wm_base: &XdgWmBase,
        event: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = event {
            wm_base.pong(serial);
        }
    }
}

impl Dispatch<XdgSurface, ()> for App {
    fn event(
        state: &mut Self,
        xdg_surface: &XdgSurface,
        event: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = event {
            // Ack, but deliberately do NOT revisit the corner radius here. That omission
            // is the entire point of the reproducer.
            xdg_surface.ack_configure(serial);
            state.configures += 1;
        }
    }
}

delegate_noop!(App: WlCompositor);
delegate_noop!(App: ignore WlSurface);
delegate_noop!(App: ignore XdgToplevel);
delegate_noop!(App: CosmicCornerRadiusManagerV1);
delegate_noop!(App: ignore CosmicCornerRadiusToplevelV1);

fn main() {
    let display_name = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "<unset>".into());
    println!("== corner-radius toplevel reproducer ==");
    println!("   WAYLAND_DISPLAY = {display_name}");

    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("could not connect to the compositor: {e}");
            std::process::exit(2);
        }
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());

    let mut app = App::default();
    if let Err(e) = queue.roundtrip(&mut app) {
        eprintln!("registry roundtrip failed: {e}");
        std::process::exit(2);
    }

    let (Some(compositor), Some(wm_base), Some(radius_mgr)) = (
        app.compositor.clone(),
        app.wm_base.clone(),
        app.radius_mgr.clone(),
    ) else {
        eprintln!(
            "missing globals (compositor={}, xdg_wm_base={}, corner_radius_manager={})",
            app.compositor.is_some(),
            app.wm_base.is_some(),
            app.radius_mgr.is_some()
        );
        std::process::exit(2);
    };

    // --- map a toplevel -----------------------------------------------------------
    let surface = compositor.create_surface(&qh, ());
    let xdg_surface = wm_base.get_xdg_surface(&surface, &qh, ());
    let toplevel = xdg_surface.get_toplevel(&qh, ());
    toplevel.set_app_id("corner-radius-toplevel-repro".to_string());
    toplevel.set_title("corner radius toplevel repro".to_string());
    surface.commit();
    if let Err(e) = queue.roundtrip(&mut app) {
        eprintln!("initial configure roundtrip failed: {e}");
        std::process::exit(2);
    }
    println!("   step 1: toplevel mapped, {} configure(s) acked", app.configures);

    // --- legal state: big geometry, radius that fits ------------------------------
    xdg_surface.set_window_geometry(0, 0, BIG, BIG);
    surface.commit();
    if let Err(e) = queue.roundtrip(&mut app) {
        eprintln!("geometry roundtrip failed: {e}");
        std::process::exit(2);
    }
    println!("   step 2: window geometry {BIG}x{BIG}");

    let _radius = {
        let r = radius_mgr.get_corner_radius(&toplevel, &qh, ());
        r.set_radius(RADIUS, RADIUS, RADIUS, RADIUS);
        r
    };
    surface.commit();
    if let Err(e) = queue.roundtrip(&mut app) {
        println!("   UNEXPECTED: error while setting a LEGAL radius ({RADIUS} on {BIG}x{BIG})");
        println!("   {e}");
        println!("\nGREEN-ish: failed earlier than the reproducer intends; mechanism differs.");
        std::process::exit(1);
    }
    println!("   step 3: radius {RADIUS} accepted at {BIG}x{BIG} (legal, half = {})", BIG / 2);

    // --- the buggy behaviour: shrink, never re-set the radius ---------------------
    xdg_surface.set_window_geometry(0, 0, SMALL, SMALL);
    surface.commit();
    println!(
        "   step 4: shrank geometry to {SMALL}x{SMALL} WITHOUT re-setting the radius \
         (radius {RADIUS} vs allowed {})",
        SMALL / 2
    );

    for attempt in 1..=3 {
        match queue.roundtrip(&mut app) {
            Err(e) => {
                println!("\nRED - reproduced. The compositor killed us:");
                println!("   {e}");
                println!(
                    "\nThat is `radius_too_large` on cosmic_corner_radius_toplevel_v1, raised from\n\
                     the pre-commit hook on a commit that carried no set_radius request - exactly\n\
                     the storm that wedged cosmic-panel on 2026-09-05."
                );
                std::process::exit(0);
            }
            Ok(_) => {
                surface.commit();
                if attempt == 3 {
                    println!("\nGREEN - no protocol error after {attempt} roundtrips.");
                    println!(
                        "The mechanism is NOT what we think, or this compositor build already\n\
                         guards the toplevel path. Do not file anything on the current theory."
                    );
                    std::process::exit(1);
                }
            }
        }
    }
}
