use super::{CellMetrics, DEFAULT_METRICS, RenderError};
use crate::rune_candidate::dialog::Font as DialogFont;
use glyphon::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight,
    cosmic_text::{Fallback, PlatformFallback},
    fontdb,
};
use std::{collections::HashMap, ffi::OsStr, path::Path, sync::Arc, sync::OnceLock};
use unicode_script::Script;

/// Unspellable internal family name (control char rejected by `launch::font_family`)
/// binding packaged UI faces by source provenance without touching terminal face order.
const PACKAGED_UI_FAMILY: &str = "\x1fEon Packaged UI";

/// Startup typography. Validation is shared by launch parsing and font resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSettings {
    pub family: Option<String>,
    pub fallbacks: Vec<String>,
    pub ui_default: Option<String>,
    pub ui_family: Option<String>,
    pub size: f32,
    pub line_height: f32,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            family: None,
            fallbacks: Vec::new(),
            ui_default: None,
            ui_family: None,
            size: DEFAULT_METRICS.font_size,
            line_height: DEFAULT_METRICS.height / DEFAULT_METRICS.font_size,
        }
    }
}

impl FontSettings {
    pub fn has_terminal_override(&self) -> bool {
        let mut t = self.clone();
        (t.ui_default, t.ui_family) = (None, None);
        t != Self::default()
    }

    pub fn validate(&self) -> Result<(), RenderError> {
        if !self.size.is_finite()
            || !(6.0..=96.0).contains(&self.size)
            || !self.line_height.is_finite()
            || !(1.0..=3.0).contains(&self.line_height)
            || self.fallbacks.len() > 8
            || !self
                .family
                .iter()
                .chain(&self.fallbacks)
                .chain(&self.ui_default)
                .chain(&self.ui_family)
                .all(|name| eon_workspace_protocol::launch::font_family(name))
        {
            return Err(RenderError("invalid terminal typography: font size must be 6..96, line height 1..3, with at most eight fallback families and nonempty trimmed family names up to 128 bytes without controls".into()));
        }
        Ok(())
    }
}

struct OrderedFallback {
    names: Vec<&'static str>,
    common: Vec<&'static str>,
    // Script is a u8 in the exact selected unicode-script release.
    scripts: [OnceLock<Vec<&'static str>>; 256],
}

impl Fallback for OrderedFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &self.common
    }
    fn forbidden_fallback(&self) -> &[&'static str] {
        PlatformFallback.forbidden_fallback()
    }
    fn script_fallback(&self, script: Script, locale: &str) -> &[&'static str] {
        self.scripts[script as usize].get_or_init(|| {
            self.names
                .iter()
                .copied()
                .chain(
                    PlatformFallback
                        .script_fallback(script, locale)
                        .iter()
                        .copied(),
                )
                .collect()
        })
    }
}

/// Resolved fonts are admitted before native window creation and moved into its renderer.
pub struct FontSetup {
    pub(super) font_system: FontSystem,
    logical: CellMetrics,
    pub(super) family: Option<&'static str>,
    pub(super) configured: bool,
    packaged_ui_name: Option<String>,
    ui_fallback: Option<(String, Option<std::ffi::OsString>)>,
    pub(crate) ui_font_warning: Option<String>,
    /// Faces registered with Rune for heading glyphs, by Venus's face, with their family.
    rune_faces: HashMap<fontdb::ID, Result<DialogFont, String>>,
    #[cfg(test)]
    face_data_calls: std::cell::Cell<usize>,
}

impl FontSetup {
    pub fn new(settings: &FontSettings) -> Result<Self, RenderError> {
        Self::with_directories(settings, None)
    }

    /// Adds a packaged font directory list to the platform fonts; fontdb reads no
    /// fontconfig on macOS, so Eon's Darwin package supplies its fonts this way.
    /// `directories` is an OS path list; empty entries are skipped, and a relative
    /// or missing directory fails before the window opens.
    pub fn with_directories(
        settings: &FontSettings,
        directories: Option<&OsStr>,
    ) -> Result<Self, RenderError> {
        let fonts = load_directories(FontSystem::new(), directories)?;
        Self::resolve(settings, fonts, None)
    }

    pub(super) fn resolve(
        settings: &FontSettings,
        mut font_system: FontSystem,
        ui_dir: Option<&OsStr>,
    ) -> Result<Self, RenderError> {
        settings.validate()?;
        for (index, name) in settings
            .family
            .iter()
            .chain(&settings.fallbacks)
            .enumerate()
        {
            let id = query_family(font_system.db(), Family::Name(name)).ok_or_else(|| {
                RenderError(format!("terminal font family is unavailable: {name}"))
            })?;
            if index == 0
                && settings.family.is_some()
                && !font_system.db().face(id).unwrap().monospaced
            {
                return Err(RenderError(format!(
                    "terminal primary font is not monospace: {name}"
                )));
            }
            if font_system.get_font(id, Weight::NORMAL).is_none() {
                return Err(RenderError(format!(
                    "cannot load terminal font family: {name}"
                )));
            }
        }
        let mut packaged_ui_name = settings.ui_default.clone();
        let (mut ui_fallback, mut ui_font_warning, mut missing_ui) = (None, None, None);
        if let Some(req) = settings
            .ui_family
            .as_deref()
            .filter(|req| settings.ui_default.as_deref() != Some(*req))
        {
            let found = query_family(font_system.db(), Family::Name(req));
            if found.is_some_and(|id| font_system.get_font(id, Weight::NORMAL).is_some()) {
                font_system.db_mut().set_sans_serif_family(req);
                ui_fallback = Some((req.to_owned(), ui_dir.map(OsStr::to_os_string)));
            } else {
                let why = if found.is_some() {
                    "cannot load interface font family"
                } else {
                    "interface font family is unavailable"
                };
                missing_ui = Some((why, req));
            }
        }
        if ui_fallback.is_none() {
            if let Some(def) =
                bind_packaged_ui(&mut font_system, ui_dir, settings.ui_default.as_deref())?
            {
                if let Some((why, req)) = missing_ui {
                    ui_font_warning = Some(format!("{why}: {req}; falling back to {def}"));
                }
                packaged_ui_name = Some(def);
            } else if let Some((why, req)) = missing_ui {
                return Err(RenderError(format!("{why}: {req}")));
            } else if query_family(font_system.db(), Family::SansSerif).is_none()
                && let Some(id) = first_glyph_face(
                    &mut font_system,
                    settings.size,
                    Family::SansSerif,
                    Shaping::Basic,
                )
            {
                let name = font_system.db().face(id).unwrap().families[0].0.clone();
                font_system.db_mut().set_sans_serif_family(name);
            }
        }
        let family = if settings.family.is_some() || !settings.fallbacks.is_empty() {
            let primary = if let Some(name) = &settings.family {
                name.clone()
            } else {
                let id = first_glyph_face(
                    &mut font_system,
                    settings.size,
                    Family::Monospace,
                    Shaping::Advanced,
                )
                .ok_or_else(|| RenderError("no usable monospace font is installed".into()))?;
                font_system.db().face(id).unwrap().families[0].0.clone()
            };
            // ponytail: cosmic-text requires static family names; at most nine bounded
            // startup names live for this process. Revisit with upstream runtime lists/live reload.
            let primary: &'static str = Box::leak(primary.into_boxed_str());
            let names: Vec<&'static str> = settings
                .fallbacks
                .iter()
                .map(|name| &*Box::leak(name.clone().into_boxed_str()))
                .collect();
            let common = names
                .iter()
                .copied()
                .chain(PlatformFallback.common_fallback().iter().copied())
                .collect();
            let (locale, db) = font_system.into_locale_and_db();
            font_system = FontSystem::new_with_locale_and_db_and_fallback(
                locale,
                db,
                OrderedFallback {
                    names,
                    common,
                    scripts: std::array::from_fn(|_| OnceLock::new()),
                },
            );
            Some(primary)
        } else {
            None
        };
        let width = if let Some(family) = family {
            let mut buffer =
                Buffer::new(&mut font_system, Metrics::new(settings.size, settings.size));
            buffer.set_text(
                " ",
                &Attrs::new().family(Family::Name(family)),
                Shaping::Advanced,
                None,
            );
            buffer
                .line_layout(&mut font_system, 0)
                .and_then(|lines| lines.first())
                .map(|line| line.w)
                .filter(|width| width.is_finite() && *width > 0.0)
                .ok_or_else(|| {
                    RenderError("terminal primary font has no usable cell advance".into())
                })?
        } else {
            DEFAULT_METRICS.width * settings.size / DEFAULT_METRICS.font_size
        };
        Ok(Self {
            font_system,
            logical: CellMetrics {
                scale: 1.0,
                width,
                height: settings.size * settings.line_height,
                font_size: settings.size,
                padding: DEFAULT_METRICS.padding,
            },
            family,
            configured: settings.has_terminal_override(),
            packaged_ui_name,
            ui_fallback,
            ui_font_warning,
            rune_faces: Default::default(),
            #[cfg(test)]
            face_data_calls: Default::default(),
        })
    }

    #[must_use]
    pub fn metrics(&self, scale: f64) -> CellMetrics {
        self.logical.scaled(scale)
    }

    fn face_data(&self, id: fontdb::ID) -> Option<(String, Arc<[u8]>, u32)> {
        #[cfg(test)]
        self.face_data_calls.set(self.face_data_calls.get() + 1);
        let db = self.font_system.db();
        let raw = db.face(id)?.families.first()?.0.as_str();
        let family = if raw == PACKAGED_UI_FAMILY {
            self.packaged_ui_name.as_deref()?
        } else {
            raw
        };
        db.with_face_data(id, |b, i| (family.to_owned(), Arc::from(b), i))
    }

    pub(crate) fn admit_startup(
        settings: &FontSettings,
        dirs: Option<&OsStr>,
        ui_dir: Option<&OsStr>,
        workspace: bool,
    ) -> Result<(Self, Option<DialogFont>), RenderError> {
        let fs = load_directories(FontSystem::new(), dirs)?;
        let mut fonts = Self::resolve(settings, fs, ui_dir)?;
        let mut text = rune::text::TextSystem::new_local(&[], ("Inter", "ui-monospace"));
        let dialog = rune::text::lend(&mut text, || fonts.admit_rune_dialog_font())?;
        Ok((fonts, workspace.then_some(dialog)))
    }

    pub(crate) fn admit_rune_dialog_font(&mut self) -> Result<DialogFont, RenderError> {
        let err = match self.rune_dialog_font() {
            Ok(font) => {
                self.ui_fallback = None;
                return Ok(font);
            }
            Err(err) => err,
        };
        let Some((req, ui_dir)) = self.ui_fallback.take() else {
            return Err(err);
        };
        let name = self.packaged_ui_name.as_deref();
        let Some(def) = bind_packaged_ui(&mut self.font_system, ui_dir.as_deref(), name)? else {
            return Err(err);
        };
        self.ui_font_warning = Some(format!(
            "interface font family cannot be used for dialogs: {req} ({err}); falling back to {def}"
        ));
        self.packaged_ui_name = Some(def);
        self.rune_dialog_font()
    }

    pub(crate) fn rune_dialog_font(&mut self) -> Result<DialogFont, RenderError> {
        let (family, bytes, index) = query_family(self.font_system.db(), Family::SansSerif)
            .and_then(|id| self.face_data(id))
            .ok_or_else(|| RenderError("no usable UI sans font for the Rune dialog".into()))?;
        DialogFont::new(family, bytes, index).map_err(RenderError)
    }

    /// Registers with Rune the face Venus's layout chose for a heading glyph, admitted only
    /// once Rune shapes `sample` in that face (bytes and collection index) alone, and names its
    /// family there (eon-yp6vg.12).
    pub(crate) fn rune_face(
        &mut self,
        id: fontdb::ID,
        sample: &str,
    ) -> Result<&'static str, String> {
        if !self.rune_faces.contains_key(&id) {
            let entry = self
                .face_data(id)
                .ok_or_else(|| format!("Venus's heading face {id:?} has no data"))
                .and_then(|(family, bytes, index)| {
                    DialogFont::shaping(family, bytes, index, sample.into())
                });
            self.rune_faces.insert(id, entry);
        }
        self.rune_faces[&id]
            .as_ref()
            .map(DialogFont::family)
            .map_err(Clone::clone)
    }

    #[cfg(test)]
    pub(crate) fn reject_rune_faces_for_test(&mut self) {
        for font in self.rune_faces.values_mut().flatten() {
            font.reject_face_for_test();
        }
    }

    /// Why Rune no longer shapes an admitted heading face as admitted, if it does not.
    pub(crate) fn rune_face_problem(&mut self) -> Option<String> {
        self.rune_faces.values_mut().find_map(|font| {
            let font = font.as_mut().ok()?;
            (!font.validate()).then(|| format!("Rune selected another face for {}", font.family()))
        })
    }

    /// Shape header text, such as tab labels and hints, in the font file at `path` alone instead
    /// of the platform's sans-serif choice. The database's other faces of that file's family
    /// leave it, so a layout check measures one known file whatever else is installed.
    pub fn set_header_font_file(&mut self, path: &std::path::Path) -> Result<(), RenderError> {
        let db = self.font_system.db_mut();
        let loaded = db.load_font_source(fontdb::Source::File(path.into()));
        let family = loaded
            .first()
            .and_then(|&id| db.face(id))
            .and_then(|face| face.families.first())
            .map(|(name, _)| name.clone())
            .ok_or_else(|| RenderError(format!("no font face in {}", path.display())))?;
        let others = db
            .faces()
            .filter(|face| {
                !loaded.contains(&face.id) && face.families.iter().any(|(name, _)| *name == family)
            })
            .map(|face| face.id)
            .collect::<Vec<_>>();
        for id in others {
            db.remove_face(id);
        }
        db.set_sans_serif_family(family.as_str());
        if !query_family(db, Family::SansSerif).is_some_and(|id| loaded.contains(&id)) {
            return Err(RenderError(format!(
                "header text would not use {}",
                path.display()
            )));
        }
        Ok(())
    }

    /// Header text's shaped width at `metrics`, as the renderer measures tab labels and hints.
    pub fn measure_header_text(&mut self, metrics: CellMetrics, text: &str) -> f32 {
        crate::contour::fit_header_text(&mut self.font_system, metrics, text, f32::INFINITY).1
    }
}

fn first_glyph_face(
    fonts: &mut FontSystem,
    size: f32,
    family: Family<'_>,
    shaping: Shaping,
) -> Option<fontdb::ID> {
    let mut buf = Buffer::new(fonts, Metrics::new(size, size));
    buf.set_text(" ", &Attrs::new().family(family), shaping, None);
    buf.shape_until_scroll(fonts, false);
    buf.layout_runs()
        .flat_map(|r| r.glyphs)
        .next()
        .map(|g| g.font_id)
}

fn check_dir(path: &Path) -> Result<(), RenderError> {
    (path.is_absolute() && path.is_dir())
        .then_some(())
        .ok_or_else(|| {
            RenderError(format!(
                "font directory is relative or unavailable: {}",
                path.display()
            ))
        })
}

fn query_family(db: &fontdb::Database, family: Family<'_>) -> Option<fontdb::ID> {
    db.query(&fontdb::Query {
        families: &[family],
        ..Default::default()
    })
}

fn bind_packaged_ui(
    fonts: &mut FontSystem,
    dir: Option<&OsStr>,
    name: Option<&str>,
) -> Result<Option<String>, RenderError> {
    let Some(dir) = dir else {
        return match name {
            Some(n) => Err(RenderError(format!(
                "packaged interface font directory is required for default family: {n}"
            ))),
            None => Ok(None),
        };
    };
    check_dir(Path::new(dir))?;
    let mut pkg = fontdb::Database::new();
    pkg.load_fonts_dir(Path::new(dir));
    let family = name
        .or_else(|| {
            pkg.faces()
                .filter_map(|f| Some(f.families.first()?.0.as_str()))
                .min()
        })
        .ok_or_else(|| RenderError("packaged interface font directory has no usable fonts".into()))?
        .to_owned();
    if query_family(&pkg, Family::Name(&family)).is_none() {
        return Err(RenderError(format!(
            "packaged interface font family is unavailable: {family}"
        )));
    }
    let db = fonts.db_mut();
    for mut face in pkg
        .faces()
        .filter(|f| f.families.iter().any(|(n, _)| n == &family))
        .cloned()
    {
        face.families.truncate(1);
        face.families[0].0 = PACKAGED_UI_FAMILY.into();
        db.push_face_info(face);
    }
    db.set_sans_serif_family(PACKAGED_UI_FAMILY);
    if !query_family(fonts.db(), Family::SansSerif)
        .is_some_and(|id| fonts.get_font(id, Weight::NORMAL).is_some())
    {
        return Err(RenderError(format!(
            "cannot load packaged interface font family: {family}"
        )));
    }
    Ok(Some(family))
}

fn load_directories(
    font_system: FontSystem,
    directories: Option<&OsStr>,
) -> Result<FontSystem, RenderError> {
    let Some(directories) = directories else {
        return Ok(font_system);
    };
    // cosmic-text indexes monospace faces at construction, so rebuild after loading.
    let (locale, mut db) = font_system.into_locale_and_db();
    for directory in std::env::split_paths(directories) {
        if directory.as_os_str().is_empty() {
            continue;
        }
        check_dir(&directory)?;
        db.load_fonts_dir(directory);
    }
    Ok(FontSystem::new_with_locale_and_db(locale, db))
}

#[cfg(test)]
mod tests {
    use super::super::{cells::NERD_FONT_FAMILY, shaping};
    use super::*;

    impl FontSetup {
        pub(crate) fn sans_serif_family_name(&self) -> Option<&str> {
            let db = self.font_system.db();
            let raw = db.face(query_family(db, Family::SansSerif)?)?.families[0]
                .0
                .as_str();
            if raw == PACKAGED_UI_FAMILY {
                self.packaged_ui_name.as_deref()
            } else {
                Some(raw)
            }
        }
    }

    /// A collection face is admitted by its index: Rune shapes the glyph in that very face, and
    /// a face Rune stops selecting is reported.
    #[test]
    fn rune_admits_a_heading_face_only_where_it_shapes_in_that_face() {
        let mut fonts = FontSetup::new(&FontSettings::default()).unwrap();
        let path = std::env::var_os("EON_VENUS_TEST_FONT_COLLECTION")
            .expect("run in nix develop with the packaged font collection fixture");
        let source = fontdb::Source::Binary(std::sync::Arc::new(std::fs::read(path).unwrap()));
        let db = fonts.font_system.db_mut();
        let collection = db
            .load_font_source(source)
            .into_iter()
            .find(|id| db.face(*id).is_some_and(|face| face.index > 0))
            .expect("the font collection has a nonzero face index");
        let family = fonts.rune_face(collection, "A").unwrap();
        assert_eq!(fonts.face_data_calls.get(), 1);
        assert_eq!(fonts.rune_face(collection, "A"), Ok(family));
        assert_eq!(fonts.face_data_calls.get(), 1);
        assert_eq!(fonts.rune_face_problem(), None);
        fonts.reject_rune_faces_for_test();
        assert!(fonts.rune_face_problem().is_some());
    }

    #[test]
    fn packaged_font_directories_supply_fallbacks_missing_from_platform_fonts() {
        let original = FontSystem::new();
        let face = |name: &str| {
            original
                .db()
                .face(
                    original
                        .db()
                        .query(&fontdb::Query {
                            families: &[Family::Name(name)],
                            ..Default::default()
                        })
                        .expect("the accepted font environment supplies the tested face"),
                )
                .unwrap()
                .clone()
        };
        let directory = |name: &str| {
            let fontdb::Source::File(path) = face(name).source else {
                panic!("fontconfig supplies {name} as a file");
            };
            path.parent().unwrap().to_path_buf()
        };
        // Model stock macOS: platform fonts lack Eon's default fallback families.
        let platform = || {
            let mut db = fontdb::Database::new();
            for name in ["DejaVu Sans", "DejaVu Sans Mono"] {
                db.push_face_info(face(name));
            }
            FontSystem::new_with_locale_and_db("en-US".into(), db)
        };
        let settings = FontSettings {
            fallbacks: vec![NERD_FONT_FAMILY.into(), "Accelerando Terminal".into()],
            ..FontSettings::default()
        };
        assert!(
            FontSetup::resolve(&settings, platform(), None)
                .err()
                .unwrap()
                .to_string()
                .contains("unavailable")
        );
        let directories = std::env::join_paths([
            Default::default(),
            directory(NERD_FONT_FAMILY),
            directory("Accelerando Terminal"),
        ])
        .unwrap();
        FontSetup::resolve(
            &settings,
            load_directories(platform(), Some(&directories)).unwrap(),
            None,
        )
        .unwrap();
        for missing in ["/nonexistent/venus-fonts", "relative/venus-fonts"] {
            assert!(
                load_directories(platform(), Some(OsStr::new(missing)))
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("font directory is relative or unavailable")
            );
        }
    }

    #[test]
    fn ordered_terminal_fallbacks_preserve_readable_generic_ui_text() {
        let original = FontSystem::new();
        let mut db = fontdb::Database::new();
        for name in ["DejaVu Sans", "DejaVu Sans Mono", NERD_FONT_FAMILY] {
            let face = original
                .db()
                .face(
                    original
                        .db()
                        .query(&fontdb::Query {
                            families: &[Family::Name(name)],
                            ..Default::default()
                        })
                        .expect("the accepted font environment supplies the tested face"),
                )
                .unwrap()
                .clone();
            db.push_face_info(face);
        }
        // Model a platform generic name that is not installed, as with Open Sans.
        db.set_sans_serif_family("Unavailable UI Sans");
        let configured = FontSettings {
            family: Some("DejaVu Sans Mono".into()),
            fallbacks: vec![NERD_FONT_FAMILY.into()],
            ..FontSettings::default()
        };
        let mut platform = FontSystem::new_with_locale_and_db("en-US".into(), db.clone());
        let expected =
            first_glyph_face(&mut platform, 16.0, Family::SansSerif, Shaping::Basic).unwrap();
        for settings in [FontSettings::default(), configured] {
            let mut fonts = FontSetup::resolve(
                &settings,
                FontSystem::new_with_locale_and_db("en-US".into(), db.clone()),
                None,
            )
            .unwrap();
            for text in ["Project", "+", "?"] {
                let mut buffer = Buffer::new(&mut fonts.font_system, Metrics::new(16.0, 18.0));
                buffer.set_text(
                    text,
                    &Attrs::new().family(Family::SansSerif),
                    shaping(text),
                    None,
                );
                buffer.shape_until_scroll(&mut fonts.font_system, false);
                let glyphs: Vec<_> = buffer.layout_runs().flat_map(|run| run.glyphs).collect();
                assert_eq!(glyphs.len(), text.len());
                assert!(
                    glyphs
                        .iter()
                        .all(|glyph| glyph.glyph_id != 0 && glyph.font_id == expected),
                    "unexpected UI glyphs in {text:?} for {settings:?}"
                );
            }
            if settings == FontSettings::default() {
                let mut text = rune::text::TextSystem::new_local(&[], ("Inter", "ui-monospace"));
                let dialog = rune::text::lend(&mut text, || fonts.rune_dialog_font()).unwrap();
                assert_eq!(dialog.family(), "DejaVu Sans");
            }
        }
    }

    #[test]
    fn interface_font_provenance_override_fallback_and_terminal_isolation() {
        use super::super::cells::{cell_text_attrs, fitted_cell_font};
        let ui_dir = std::env::var_os("EON_VENUS_UI_FONT_DIR").expect("EON_VENUS_UI_FONT_DIR");
        let pkg = std::fs::read(std::env::var_os("EON_VENUS_TEST_SANS_FONT").unwrap()).unwrap();
        let orig = FontSystem::new();
        let grab = |n| {
            orig.db()
                .face(query_family(orig.db(), Family::Name(n)).unwrap())
                .unwrap()
                .clone()
        };
        let dejavu = grab("DejaVu Sans");
        let dejavu_bytes = orig
            .db()
            .with_face_data(dejavu.id, |b, _| b.to_vec())
            .unwrap();
        let mut fake = dejavu;
        fake.families[0].0 = "Open Sans".into();
        let seeded = |alias: &str| {
            let mut db = fontdb::Database::new();
            db.push_face_info(fake.clone());
            for n in ["DejaVu Sans", "DejaVu Sans Mono", NERD_FONT_FAMILY] {
                db.push_face_info(grab(n));
            }
            db.set_sans_serif_family(alias);
            FontSystem::new_with_locale_and_db("en-US".into(), db)
        };
        let mk = |d: Option<&str>, f: Option<&str>, fb: Vec<String>| FontSettings {
            fallbacks: fb,
            ui_default: d.map(str::to_owned),
            ui_family: f.map(str::to_owned),
            ..Default::default()
        };
        let (u, bad) = (
            Some(ui_dir.as_os_str()),
            Some(OsStr::new("/nonexistent/ui")),
        );
        let os = Some("Open Sans");
        let check = |def, alias, req, dir, want_fam, packaged, warn: Option<&str>| {
            let mut f = FontSetup::resolve(&mk(def, req, vec![]), seeded(alias), dir).unwrap();
            let mut text = rune::text::TextSystem::new_local(&[], ("Inter", "ui-monospace"));
            let dlg = rune::text::lend(&mut text, || f.admit_rune_dialog_font()).unwrap();
            assert_eq!((dlg.family(), f.configured), (want_fam, false));
            let want = if packaged { &pkg } else { &dejavu_bytes };
            let id = first_glyph_face(&mut f.font_system, 16.0, Family::SansSerif, Shaping::Basic)
                .unwrap();
            if packaged {
                assert!(matches!(
                    &f.font_system.db().face(id).unwrap().source,
                    fontdb::Source::File(p) | fontdb::Source::SharedFile(p, _)
                        if p.starts_with(Path::new(&ui_dir))
                ));
            }
            assert_eq!(
                f.font_system
                    .db()
                    .with_face_data(id, |b, i| (b.to_vec(), i)),
                Some((want.clone(), 0))
            );
            rune::text::lend(&mut text, || {
                let style =
                    rune::TextStyle::new(16.0, 400.0).family(rune::Family::Named(dlg.family()));
                let lay =
                    rune::text::with_text(|ts| ts.layout_rich("Shortcuts", &[], style, 1.0, None));
                let run = lay.lines().next().unwrap().runs().next().unwrap();
                assert_eq!(
                    (run.font().data.as_ref(), run.font().index),
                    (want.as_slice(), 0)
                );
            });
            assert_eq!(f.ui_font_warning.is_some(), warn.is_some());
            if let Some(n) = warn {
                let w = f.ui_font_warning.as_deref().unwrap();
                assert!(w.contains(n) && w.contains("Open Sans"), "{w}");
            }
        };
        check(os, "DejaVu Sans", None, u, "Open Sans", true, None);
        check(os, "DejaVu Sans", os, u, "Open Sans", true, None);
        check(None, "DejaVu Sans", None, u, "Open Sans", true, None);
        let dj = Some("DejaVu Sans");
        for dir in [u, None, bad] {
            check(
                os,
                "Unavailable UI Sans",
                dj,
                dir,
                "DejaVu Sans",
                false,
                None,
            );
        }
        for req in ["EonMissingUiFont", NERD_FONT_FAMILY] {
            check(
                os,
                "DejaVu Sans",
                Some(req),
                u,
                "Open Sans",
                true,
                Some(req),
            );
        }
        for (d, req, dir, err) in [
            (None, Some("EonMissingUiFont"), None, "unavailable"),
            (os, None, None, "directory is required"),
            (
                os,
                None,
                Some(OsStr::new("relative/ui")),
                "relative or unavailable",
            ),
            (os, None, bad, "relative or unavailable"),
            (os, Some("EonMissingUiFont"), bad, "relative or unavailable"),
        ] {
            let e = FontSetup::resolve(&mk(d, req, vec![]), seeded("DejaVu Sans"), dir)
                .err()
                .unwrap();
            assert!(e.to_string().contains(err), "{e}");
        }
        // Rune rejecting an explicit family with no packaged default fails admission.
        let mut no_def = FontSetup::resolve(
            &mk(None, Some(NERD_FONT_FAMILY), vec![]),
            seeded("DejaVu Sans"),
            None,
        )
        .unwrap();
        let mut text = rune::text::TextSystem::new_local(&[], ("Inter", "ui-monospace"));
        assert!(rune::text::lend(&mut text, || no_def.admit_rune_dialog_font()).is_err());
        for fb in [vec![], vec![NERD_FONT_FAMILY.into()]] {
            let sample = |d, req, dir| {
                let mut f = FontSetup::resolve(&mk(d, req, fb.clone()), seeded("DejaVu Sans"), dir)
                    .unwrap();
                let m = f.metrics(1.0);
                let cf = fitted_cell_font(&mut f.font_system, m, f.family, f.configured);
                let glyphs: Vec<_> = ["A", "─", "│", "┌", "⣿", "\u{e0b0}"]
                    .into_iter()
                    .map(|ch| {
                        let mut b =
                            Buffer::new(&mut f.font_system, Metrics::new(cf.size, m.height));
                        b.set_text(
                            ch,
                            &cell_text_attrs(cf, ch, false, (true, false)),
                            Shaping::Advanced,
                            None,
                        );
                        b.shape_until_scroll(&mut f.font_system, false);
                        let g = &b.layout_runs().next().unwrap().glyphs[0];
                        let face = f
                            .font_system
                            .db()
                            .with_face_data(g.font_id, |b, i| (b.to_vec(), i));
                        (face.unwrap(), g.glyph_id)
                    })
                    .collect();
                (f.configured, f.family, m, cf, glyphs)
            };
            let base = sample(None, None, None);
            for (d, req, dir) in [(os, None, u), (os, Some("DejaVu Sans"), u)] {
                assert!(base == sample(d, req, dir));
            }
        }
    }
}
