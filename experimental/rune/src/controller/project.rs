use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use rizz_core::{BuiltinKind, DeviceKind, Document, ProjectId};
use rizz_media::{ImportOptions, MediaCache, import::VerifiedSnapshot};
use rizz_persist::paths::{MediaLocation, resolve_verified_media};
use rizz_persist::{Extensions, LoadedProject, ParamCodec, SaveOptions, open_project, save_atomic};

struct Builtins;

impl ParamCodec for Builtins {
    fn models_number(&self, ty: &str, key: &str) -> bool {
        BuiltinKind::from_type_str(ty)
            .is_some_and(|kind| rizz_dsp::builtin_params(kind).iter().any(|p| p.key == key))
    }

    fn choices(&self, ty: &str, key: &str) -> Option<&'static [&'static str]> {
        let desc = rizz_dsp::builtin_params(BuiltinKind::from_type_str(ty)?)
            .iter()
            .find(|p| p.key == key)?;
        desc.is_discrete().then_some(desc.choices)
    }
}

pub(super) fn load(source: &Path) -> Result<LoadedProject> {
    let loaded =
        open_project(source, &Builtins).with_context(|| format!("opening {}", source.display()))?;
    ensure!(!loaded.read_only, "{}", rizz_persist::READ_ONLY_BANNER);
    let doc = &loaded.document;
    for device in doc
        .tracks()
        .iter()
        .flat_map(|t| t.devices())
        .chain(doc.master().devices())
    {
        if let DeviceKind::Clap { plugin_name, .. } = device.kind() {
            bail!(
                "External plugins are unsupported: {plugin_name} ({})",
                device.id()
            );
        }
    }
    Ok(loaded)
}

pub(super) fn decode(
    doc: &Document,
    source: &Path,
    rate: u32,
    warnings: &mut Vec<String>,
) -> Result<Arc<MediaCache>> {
    let cache = Arc::new(MediaCache::new());
    for media in doc.media().values() {
        let path = match resolve_verified_media(media, Some(source))? {
            MediaLocation::Relative(p) | MediaLocation::Absolute(p) => p,
            MediaLocation::Missing => bail!("Missing media: {}", media.path_absolute()),
        };
        let options = ImportOptions {
            media_id: Some(media.id()),
            engine_rate: Some(rate),
            cache: Some(cache.clone()),
            ..Default::default()
        };
        let decoded = VerifiedSnapshot::capture(&path, media, 256 << 20)?
            .import(options)
            .with_context(|| format!("decoding {}", path.display()))?;
        ensure!(
            &decoded.content_hash == media.content_hash(),
            "Media changed: {}",
            path.display()
        );
        warnings.extend(decoded.warnings.iter().map(ToString::to_string));
    }
    Ok(cache)
}

pub(super) fn publish(
    source: &Path,
    target: &Path,
    doc: &Document,
    extensions: &Extensions,
) -> Result<PathBuf> {
    let target = std::path::absolute(target)?;
    let dir = source.parent().context("source has no directory")?;
    ensure!(
        target.parent() == Some(dir) && target != source,
        "choose a new sibling file"
    );
    ensure!(
        target
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("rizz")),
        "expected .rizz"
    );
    // save_atomic replaces its target. Give it a fresh private directory;
    // only hard_link publishes under the requested name (atomic create-new,
    // even for concurrent writers, aliases, or dangling destination links).
    let stage = dir.join(format!(".rune-{}", ProjectId::new()));
    fs::create_dir(&stage).context("creating copy staging directory")?;
    let file = stage.join("verified.rizz");
    let result = (|| -> Result<()> {
        save_atomic(&file, doc, extensions, &Builtins, &SaveOptions::default())?;
        fs::hard_link(&file, &target)
            .with_context(|| format!("publishing {}", target.display()))?;
        Ok(())
    })();
    let _ = fs::remove_file(file);
    let _ = fs::remove_dir(stage);
    result?;
    #[cfg(unix)]
    let _ = fs::File::open(dir).and_then(|f| f.sync_all());
    Ok(target)
}
