use tauri::WebviewWindow;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
use windows::core::Interface;

pub fn rest(panel: &WebviewWindow, asleep: bool) {
    let _ = panel.with_webview(move |webview| unsafe {
        let controller = webview.controller();
        let core = controller.CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_3>());
        if asleep {
            let _ = controller.SetIsVisible(false);
            if let Ok(core) = core {
                let _ = core.TrySuspend(None);
            }
        } else {
            if let Ok(core) = core {
                let _ = core.Resume();
            }
            let _ = controller.SetIsVisible(true);
        }
    });
}
