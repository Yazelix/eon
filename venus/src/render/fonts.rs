use super::{CellMetrics, DEFAULT_METRICS, RenderError};
use glyphon::{
    Attrs, Buffer, Family, FontSystem, Metrics, Shaping, Weight,
    cosmic_text::{Fallback, PlatformFallback},
    fontdb,
};
use std::{ffi::OsStr, sync::OnceLock};
use unicode_script::Script;

/// Startup typography. Validation is shared by launch parsing and font resolution.
#[derive(Clone, Debug, PartialEq)]
pub struct FontSettings {
    pub family: Option<String>,
    pub fallbacks: Vec<String>,
    pub size: f32,
    pub line_height: f32,
}

impl Default for FontSettings {
    fn default() -> Self {
        Self {
            family: None,
            fallbacks: Vec::new(),
            size: DEFAULT_METRICS.font_size,
            line_height: DEFAULT_METRICS.height / DEFAULT_METRICS.font_size,
        }
    }
}

impl FontSettings {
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
    /// Faces registered with Rune for heading glyphs, by Venus's face, with their family.
    #[cfg(feature = "candidate-rune")]
    rune_faces:
        std::collections::HashMap<fontdb::ID, Result<crate::rune_candidate::dialog::Font, String>>,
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
        Self::resolve(settings, load_directories(FontSystem::new(), directories)?)
    }

    pub(super) fn resolve(
        settings: &FontSettings,
        mut font_system: FontSystem,
    ) -> Result<Self, RenderError> {
        settings.validate()?;
        for (index, name) in settings
            .family
            .iter()
            .chain(&settings.fallbacks)
            .enumerate()
        {
            let id = font_system
                .db()
                .query(&fontdb::Query {
                    families: &[Family::Name(name)],
                    ..Default::default()
                })
                .ok_or_else(|| {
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
        let family = if settings.family.is_some() || !settings.fallbacks.is_empty() {
            if font_system
                .db()
                .query(&fontdb::Query {
                    families: &[Family::SansSerif],
                    ..Default::default()
                })
                .is_none()
            {
                // Resolve UI text through the original platform fallback before
                // terminal-only fallbacks can select a symbol face for ASCII.
                if let Some(id) = platform_ui_face(&mut font_system, settings.size) {
                    let name = font_system.db().face(id).unwrap().families[0].0.clone();
                    font_system.db_mut().set_sans_serif_family(name);
                }
            }
            let primary = if let Some(name) = &settings.family {
                name.clone()
            } else {
                let mut buffer =
                    Buffer::new(&mut font_system, Metrics::new(settings.size, settings.size));
                buffer.set_text(
                    " ",
                    &Attrs::new().family(Family::Monospace),
                    Shaping::Advanced,
                    None,
                );
                buffer.shape_until_scroll(&mut font_system, false);
                let id = buffer
                    .layout_runs()
                    .flat_map(|run| run.glyphs)
                    .next()
                    .ok_or_else(|| RenderError("no usable monospace font is installed".into()))?
                    .font_id;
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
            configured: settings != &FontSettings::default(),
            #[cfg(feature = "candidate-rune")]
            rune_faces: Default::default(),
        })
    }

    #[must_use]
    pub fn metrics(&self, scale: f64) -> CellMetrics {
        self.logical.scaled(scale)
    }

    #[cfg(feature = "candidate-rune")]
    pub(crate) fn rune_dialog_font(
        &mut self,
    ) -> Result<crate::rune_candidate::dialog::Font, RenderError> {
        let id = self
            .font_system
            .db()
            .query(&fontdb::Query {
                families: &[Family::SansSerif],
                ..Default::default()
            })
            .or_else(|| {
                // The configured path already resolved the alias before installing its terminal fallbacks.
                self.family
                    .is_none()
                    .then(|| platform_ui_face(&mut self.font_system, self.logical.font_size))
                    .flatten()
            });
        let db = self.font_system.db();
        let (family, bytes, index) = id
            .and_then(|id| {
                let family = db.face(id)?.families.first()?.0.clone();
                db.with_face_data(id, |bytes, index| {
                    (family, std::sync::Arc::<[u8]>::from(bytes), index)
                })
            })
            .ok_or_else(|| RenderError("no usable UI sans font for the Rune dialog".into()))?;
        crate::rune_candidate::dialog::Font::new(family, bytes, index).map_err(RenderError)
    }

    /// Registers with Rune the face Venus's layout chose for a heading glyph, admitted only
    /// once Rune shapes `sample` in that face (bytes and collection index) alone, and names its
    /// family there (eon-yp6vg.12).
    #[cfg(feature = "candidate-rune")]
    pub(crate) fn rune_face(
        &mut self,
        id: fontdb::ID,
        sample: &str,
    ) -> Result<&'static str, String> {
        let db = self.font_system.db();
        self.rune_faces
            .entry(id)
            .or_insert_with(|| {
                let family = db
                    .face(id)
                    .and_then(|face| Some(face.families.first()?.0.clone()));
                let face = family.and_then(|family| {
                    db.with_face_data(id, |bytes, index| {
                        (family, std::sync::Arc::<[u8]>::from(bytes), index)
                    })
                });
                let (family, bytes, index) =
                    face.ok_or_else(|| format!("Venus's heading face {id:?} has no data"))?;
                crate::rune_candidate::dialog::Font::shaping(family, bytes, index, sample.into())
            })
            .as_ref()
            .map(crate::rune_candidate::dialog::Font::family)
            .map_err(Clone::clone)
    }

    #[cfg(all(test, feature = "candidate-rune"))]
    pub(crate) fn reject_rune_faces_for_test(&mut self) {
        for font in self.rune_faces.values_mut().flatten() {
            font.reject_face_for_test();
        }
    }

    /// Why Rune no longer shapes an admitted heading face as admitted, if it does not.
    #[cfg(feature = "candidate-rune")]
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
        let chosen = db.query(&fontdb::Query {
            families: &[Family::SansSerif],
            ..Default::default()
        });
        if !chosen.is_some_and(|id| loaded.contains(&id)) {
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

fn platform_ui_face(fonts: &mut FontSystem, size: f32) -> Option<fontdb::ID> {
    let mut buffer = Buffer::new(fonts, Metrics::new(size, size));
    buffer.set_text(
        " ",
        &Attrs::new().family(Family::SansSerif),
        Shaping::Basic,
        None,
    );
    buffer.shape_until_scroll(fonts, false);
    buffer
        .layout_runs()
        .flat_map(|run| run.glyphs)
        .next()
        .map(|glyph| glyph.font_id)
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
        if !directory.is_absolute() || !directory.is_dir() {
            return Err(RenderError(format!(
                "font directory is relative or unavailable: {}",
                directory.display()
            )));
        }
        db.load_fonts_dir(directory);
    }
    Ok(FontSystem::new_with_locale_and_db(locale, db))
}

#[cfg(test)]
mod tests {
    use super::super::{cells::NERD_FONT_FAMILY, shaping};
    use super::*;

    /// A collection face is admitted by its index: Rune shapes the glyph in that very face, and
    /// a face Rune stops selecting is reported.
    #[cfg(feature = "candidate-rune")]
    #[test]
    fn rune_admits_a_heading_face_only_where_it_shapes_in_that_face() {
        let mut fonts = FontSetup::with_directories(&FontSettings::default(), None).unwrap();
        let face = |fonts: &FontSetup, admit: &dyn Fn(&fontdb::FaceInfo) -> bool| {
            fonts
                .font_system
                .db()
                .faces()
                .find(|face| admit(face))
                .map(|face| face.id)
        };
        let collection = face(&fonts, &|face| face.index > 0)
            .expect("the accepted font environment supplies a font collection");
        let family = fonts.rune_face(collection, "A").unwrap();
        assert_eq!(fonts.rune_face(collection, "A"), Ok(family));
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
            FontSetup::resolve(&settings, platform())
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
        let expected = platform_ui_face(&mut platform, 16.0).unwrap();
        for settings in [FontSettings::default(), configured] {
            let mut fonts = FontSetup::resolve(
                &settings,
                FontSystem::new_with_locale_and_db("en-US".into(), db.clone()),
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
        }
    }
}
