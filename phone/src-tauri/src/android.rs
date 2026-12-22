//! The bridge with the Kotlin side, which owns notifications and settings.

use std::sync::OnceLock;

use jni::objects::{GlobalRef, JClass, JString, JValue};
use jni::{JNIEnv, JavaVM};

use crate::core::{CORE, Core};
use crate::memory::News;

static KOTLIN: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// Calls a function of the Kotlin object `Link` that takes one text.
pub fn call(name: &str, text: &str) {
    let Some((vm, class)) = KOTLIN.get() else {
        return;
    };
    let Ok(mut env) = vm.attach_current_thread() else {
        return;
    };
    let result = env.new_string(text).and_then(|text| {
        let class: &JClass = class.as_obj().into();
        env.call_static_method(class, name, "(Ljava/lang/String;)V", &[JValue::Object(&text)]).map(|_| ())
    });
    if result.is_err() {
        let _ = env.exception_clear();
    }
}

fn text(env: &mut JNIEnv, value: &JString) -> String {
    env.get_string(value).map(Into::into).unwrap_or_default()
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_salientekill_notivago_phone_Link_start(mut env: JNIEnv, class: JClass, folder: JString, name: JString) {
    if let (Ok(vm), Ok(class)) = (env.get_java_vm(), env.new_global_ref(&class)) {
        let _ = KOTLIN.set((vm, class));
    }
    let (folder, name) = (text(&mut env, &folder), text(&mut env, &name));
    CORE.get_or_init(|| {
        let tell = |news: &News| {
            call("tell", &serde_json::to_string(news).unwrap_or_default());
            crate::show(news);
        };
        Core::open(folder.as_ref(), &name, Box::new(tell))
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_salientekill_notivago_phone_Link_nudge(_env: JNIEnv, _class: JClass) {
    if let Some(core) = CORE.get() {
        core.nudge();
    }
}

#[unsafe(no_mangle)]
extern "system" fn Java_io_github_salientekill_notivago_phone_Link_view<'a>(env: JNIEnv<'a>, _class: JClass<'a>) -> JString<'a> {
    let view = CORE.get().and_then(|c| serde_json::to_string(&c.view()).ok()).unwrap_or_else(|| "{}".into());
    env.new_string(view).unwrap_or_default()
}

/// A notification button was pressed: the screen asks what to do.
#[unsafe(no_mangle)]
extern "system" fn Java_io_github_salientekill_notivago_phone_Link_opened(mut env: JNIEnv, _class: JClass, what: JString) {
    let what = text(&mut env, &what);
    crate::open_with(what);
}
