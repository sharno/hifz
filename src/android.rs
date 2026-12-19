use crate::{
    Host, Page, Surah, Verse,
    practice::{Checks, Event, Passage},
    ui,
    update::{Declined, Installer, Package},
};
use anyhow::{Context, Result};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JObject, JString, JValue},
    sys::{jboolean, jint},
};
use rune::AppHandle;
use std::{cell::RefCell, path::PathBuf};

struct Android {
    vm: JavaVM,
    activity: GlobalRef,
}

impl Host for Android {
    fn read(&self, path: &str) -> Result<Vec<u8>> {
        let mut env = self.vm.get_env()?;
        let name = env.new_string(path)?;
        let bytes = env
            .call_method(
                &self.activity,
                "readAsset",
                "(Ljava/lang/String;)[B",
                &[JValue::Object(&name)],
            )?
            .l()?;
        Ok(env.convert_byte_array(JByteArray::from(bytes))?)
    }
    fn save(&self, page: Page, verse: Verse) -> Result<()> {
        self.vm.get_env()?.call_method(
            &self.activity,
            "save",
            "(III)V",
            &[
                i32::from(page.0).into(),
                i32::from(verse.surah.0).into(),
                i32::from(verse.ayah).into(),
            ],
        )?;
        Ok(())
    }
    fn microphone(&self) -> Option<&dyn crate::Microphone> {
        Some(self)
    }
    fn installer(&self) -> Option<&dyn Installer> {
        Some(self)
    }
}

impl Installer for Android {
    fn downloads(&self) -> Result<PathBuf> {
        let mut env = self.vm.get_env()?;
        let path = env
            .call_method(&self.activity, "updates", "()Ljava/lang/String;", &[])?
            .l()?;
        let path: String = env.get_string(&JString::from(path))?.into();
        Ok(path.into())
    }
    fn install(&self, package: Package) -> Result<()> {
        let mut env = self.vm.get_env()?;
        let path = env.new_string(package.path().to_str().context("Update path")?)?;
        env.call_method(
            &self.activity,
            "install",
            "(Ljava/lang/String;)V",
            &[JValue::Object(&path)],
        )?;
        Ok(())
    }
}

impl crate::Microphone for Android {
    fn begin(&self, passage: Passage, checks: Checks) -> Result<()> {
        let mut env = self.vm.get_env()?;
        let checks = env.new_string(checks.name())?;
        env.call_method(
            &self.activity,
            "begin",
            "(IIILjava/lang/String;)V",
            &[
                i32::from(passage.surah.0).into(),
                i32::from(passage.first).into(),
                i32::from(passage.last).into(),
                JValue::Object(&checks),
            ],
        )?;
        Ok(())
    }
    fn stop(&self) -> Result<()> {
        self.vm
            .get_env()?
            .call_method(&self.activity, "finishTake", "()V", &[])?;
        Ok(())
    }
}

// Rune's entry point takes no parameters. The Activity and RuneView both initialize
// on the Android main thread, which also delivers the SDK's collected events.
enum Binding {
    Detached,
    Pending(Android, Page, Verse),
    Running(AppHandle<ui::Reader>),
}
thread_local! { static BINDING:RefCell<Binding>=const {RefCell::new(Binding::Detached)}; }

#[unsafe(no_mangle)]
extern "system" fn Java_com_sharno_hifz_MainActivity_attach(
    mut env: JNIEnv,
    activity: JObject,
    page: jint,
    surah: jint,
    ayah: jint,
) {
    let attach = || -> Result<Binding> {
        let host = Android {
            vm: env.get_java_vm()?,
            activity: env.new_global_ref(activity)?,
        };
        Ok(Binding::Pending(
            host,
            Page(page.try_into()?),
            Verse {
                surah: Surah(surah.try_into()?),
                ayah: ayah.try_into()?,
            },
        ))
    };
    match attach() {
        Ok(binding) => {
            BINDING.set(binding);
        }
        Err(e) => {
            let _ = env.throw_new("java/lang/IllegalStateException", e.to_string());
        }
    }
}

fn start() {
    if let Binding::Pending(host, page, verse) = BINDING.replace(Binding::Detached) {
        match ui::app(Box::new(host), page, verse) {
            Ok(app) => {
                BINDING.set(Binding::Running(app.handle()));
                app.run();
            }
            Err(e) => rune::App::new(rune::AppSpec::without_init(
                "Hifz",
                (400., 800.),
                |message: &String, _| rune::text(message.clone()),
            ))
            .with_state(format!("Couldn’t open Hifz · تعذّر فتح حفظ\n{e:#}"))
            .run(),
        }
    }
}
rune::android_main!(start);

#[unsafe(no_mangle)]
extern "system" fn Java_com_sharno_hifz_MainActivity_deliver(
    mut env: JNIEnv,
    _: JObject,
    json: JString,
) {
    let decode = |env: &mut JNIEnv| -> Result<Event> {
        let data: String = env.get_string(&json)?.into();
        serde_json::from_str(&data).context("Tilawa event")
    };
    if let Ok(event) = decode(&mut env) {
        BINDING.with_borrow(|binding| {
            if let Binding::Running(app) = binding {
                app.update(move |s, _| s.deliver(event, rune_time::Instant::now()));
            }
        });
    }
}
/// The system install prompt ended without installing; success replaces the process instead.
#[unsafe(no_mangle)]
extern "system" fn Java_com_sharno_hifz_MainActivity_declined(
    _: JNIEnv,
    _: JObject,
    cancelled: jboolean,
) {
    let declined = match cancelled {
        0 => Declined::Failed,
        _ => Declined::Cancelled,
    };
    BINDING.with_borrow(|binding| {
        if let Binding::Running(app) = binding {
            app.update(move |s, _| s.declined(declined));
        }
    });
}
#[unsafe(no_mangle)]
extern "system" fn Java_com_sharno_hifz_MainActivity_detach(_: JNIEnv, _: JObject) {
    BINDING.set(Binding::Detached);
}
