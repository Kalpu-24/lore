// SPDX-FileCopyrightText: 2026 Epic Games, Inc.
// SPDX-License-Identifier: MIT
//! The client's icons: thin outlines in the colour of the text beside them, drawn rather than
//! taken from a font, so they look alike on every platform.

use eframe::egui;
use egui::Color32;
use egui::Pos2;
use egui::Shape;
use egui::Stroke;
use egui::pos2;

/// The side of the square the icons are drawn on, and the width of their lines on it.
const GRID: f32 = 24.0;
const LINE: f32 = 1.9;

/// The side an icon has beside text.
pub const SIZE: f32 = 16.0;

/// An icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Archive,
    Audio,
    Box,
    Branch,
    Check,
    CheckAll,
    CheckCircle,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Close,
    Cloud,
    CloudCheck,
    Code,
    Computer,
    Copy,
    Document,
    Down,
    Expand,
    File,
    Folder,
    FolderOut,
    History,
    Home,
    Image,
    Link,
    Lock,
    Map,
    Merge,
    Model,
    More,
    Pencil,
    Person,
    Plus,
    Refresh,
    Right,
    Search,
    Settings,
    Sort,
    Trash,
    Undo,
    Unlock,
    Up,
    UpDown,
    Warning,
}

/// The extensions of the files each icon stands for; any other file takes [`Icon::File`].
const FILE_TYPES: [(Icon, &[&str]); 6] = [
    (Icon::Map, &["umap", "unity", "tscn", "scene", "level"]),
    (
        Icon::Audio,
        &["wav", "ogg", "mp3", "flac", "bnk", "wem", "aif", "aiff"],
    ),
    (
        Icon::Image,
        &[
            "png", "jpg", "jpeg", "gif", "bmp", "webp", "tga", "psd", "hdr", "exr", "dds", "tif",
            "tiff", "svg", "ico",
        ],
    ),
    (
        Icon::Model,
        &[
            "uasset", "fbx", "obj", "blend", "gltf", "glb", "usd", "ma", "mb", "max",
        ],
    ),
    (
        Icon::Code,
        &[
            "c", "cc", "cpp", "h", "hpp", "cs", "rs", "py", "js", "ts", "lua", "go", "java", "kt",
            "swift", "sh", "ps1", "bat", "usf", "ush", "hlsl", "glsl", "gd", "html", "css", "json",
            "toml", "yaml", "yml", "xml", "ini", "cfg", "uproject", "uplugin",
        ],
    ),
    (
        Icon::Document,
        &["md", "markdown", "txt", "rtf", "pdf", "doc", "docx", "csv"],
    ),
];

/// A part of an outline, on the grid.
#[derive(Clone, Copy)]
enum Part {
    /// A line to this point.
    To(f32, f32),
    /// An arc around a centre, with its radius and its first and last angle in degrees, clockwise
    /// from the right.
    Arc(f32, f32, f32, f32, f32),
    /// A circle around a centre, with its radius.
    Circle(f32, f32, f32),
}

use Part::Arc;
use Part::Circle;
use Part::To;

const CLOUD: &[Part] = &[
    Arc(9.0, 12.0, 7.0, 90.0, 343.4),
    Arc(17.5, 14.5, 4.5, 270.0, 450.0),
    To(9.0, 19.0),
];

/// A sheet with a folded corner.
const SHEET: &[Part] = &[
    To(14.0, 3.0),
    To(5.0, 3.0),
    To(5.0, 21.0),
    To(19.0, 21.0),
    To(19.0, 8.0),
    To(14.0, 3.0),
    To(14.0, 8.0),
    To(19.0, 8.0),
];

const FOLDER: &[Part] = &[
    Arc(5.0, 6.5, 2.0, 180.0, 270.0),
    To(9.3, 4.5),
    To(11.5, 7.5),
    Arc(19.0, 9.5, 2.0, 270.0, 360.0),
    Arc(19.0, 17.5, 2.0, 0.0, 90.0),
    Arc(5.0, 17.5, 2.0, 90.0, 180.0),
    To(3.0, 6.5),
];

const LOCK_BODY: &[Part] = &[
    To(4.5, 10.5),
    To(19.5, 10.5),
    To(19.5, 20.5),
    To(4.5, 20.5),
    To(4.5, 10.5),
];
/// A dot, as a circle no wider than its line.
const KEYHOLE: &[Part] = &[Circle(12.0, 15.5, 0.7)];

impl Icon {
    /// The icon of the file `name`, by its extension.
    pub fn of_file(name: &str) -> Self {
        let Some((_, extension)) = name.rsplit_once('.') else {
            return Self::File;
        };
        FILE_TYPES
            .iter()
            .find(|(_, extensions)| extensions.iter().any(|e| e.eq_ignore_ascii_case(extension)))
            .map_or(Self::File, |(icon, _)| *icon)
    }

    /// The icon's outlines, each drawn without lifting the pen.
    fn outlines(self) -> &'static [&'static [Part]] {
        match self {
            Self::Archive => &[
                &[
                    To(3.5, 4.0),
                    To(20.5, 4.0),
                    To(20.5, 8.5),
                    To(3.5, 8.5),
                    To(3.5, 4.0),
                ],
                &[To(5.0, 8.5), To(5.0, 20.0), To(19.0, 20.0), To(19.0, 8.5)],
                &[To(12.0, 11.0), To(12.0, 16.5)],
                &[To(9.0, 14.0), To(12.0, 17.0), To(15.0, 14.0)],
            ],
            Self::Audio => &[
                &[To(3.0, 10.5), To(3.0, 13.5)],
                &[To(7.5, 7.5), To(7.5, 16.5)],
                &[To(12.0, 3.5), To(12.0, 20.5)],
                &[To(16.5, 7.5), To(16.5, 16.5)],
                &[To(21.0, 10.5), To(21.0, 13.5)],
            ],
            Self::Box => &[
                &[
                    To(12.0, 2.5),
                    To(20.5, 7.2),
                    To(20.5, 16.8),
                    To(12.0, 21.5),
                    To(3.5, 16.8),
                    To(3.5, 7.2),
                    To(12.0, 2.5),
                ],
                &[To(3.5, 7.2), To(12.0, 12.0), To(20.5, 7.2)],
                &[To(12.0, 12.0), To(12.0, 21.5)],
            ],
            Self::Branch => &[
                &[
                    To(2.5, 4.0),
                    To(8.5, 4.0),
                    To(8.5, 10.0),
                    To(2.5, 10.0),
                    To(2.5, 4.0),
                ],
                &[
                    To(15.5, 4.0),
                    To(21.5, 4.0),
                    To(21.5, 10.0),
                    To(15.5, 10.0),
                    To(15.5, 4.0),
                ],
                &[
                    To(15.5, 14.0),
                    To(21.5, 14.0),
                    To(21.5, 20.0),
                    To(15.5, 20.0),
                    To(15.5, 14.0),
                ],
                &[To(8.5, 7.0), To(15.5, 7.0)],
                &[To(12.0, 7.0), To(12.0, 17.0), To(15.5, 17.0)],
            ],
            Self::Check => &[&[To(4.5, 12.5), To(9.5, 17.5), To(19.5, 7.0)]],
            Self::CheckAll => &[
                &[To(1.5, 12.5), To(6.0, 17.0), To(15.5, 7.0)],
                &[To(10.0, 15.5), To(11.8, 17.0), To(22.0, 7.0)],
            ],
            Self::CheckCircle => &[
                &[Circle(12.0, 12.0, 9.5)],
                &[To(7.5, 12.5), To(10.8, 15.8), To(16.5, 9.0)],
            ],
            Self::ChevronDown => &[&[To(6.0, 9.0), To(12.0, 15.0), To(18.0, 9.0)]],
            Self::ChevronRight => &[&[To(9.0, 6.0), To(15.0, 12.0), To(9.0, 18.0)]],
            Self::ChevronUp => &[&[To(6.0, 15.0), To(12.0, 9.0), To(18.0, 15.0)]],
            Self::Close => &[
                &[To(6.0, 6.0), To(18.0, 18.0)],
                &[To(18.0, 6.0), To(6.0, 18.0)],
            ],
            Self::Cloud => &[CLOUD],
            Self::CloudCheck => &[CLOUD, &[To(8.0, 13.0), To(11.0, 16.0), To(16.0, 11.0)]],
            Self::Code => &[
                &[To(8.0, 6.0), To(2.0, 12.0), To(8.0, 18.0)],
                &[To(16.0, 6.0), To(22.0, 12.0), To(16.0, 18.0)],
            ],
            Self::Computer => &[
                &[
                    To(3.0, 4.5),
                    To(21.0, 4.5),
                    To(21.0, 16.0),
                    To(3.0, 16.0),
                    To(3.0, 4.5),
                ],
                &[To(12.0, 16.0), To(12.0, 20.0)],
                &[To(8.0, 20.0), To(16.0, 20.0)],
            ],
            Self::Copy => &[
                &[
                    To(8.0, 3.0),
                    To(20.0, 3.0),
                    To(20.0, 17.0),
                    To(8.0, 17.0),
                    To(8.0, 3.0),
                ],
                &[To(4.0, 7.0), To(4.0, 21.0), To(16.0, 21.0)],
            ],
            Self::Document => &[
                SHEET,
                &[To(8.5, 12.5), To(15.5, 12.5)],
                &[To(8.5, 16.5), To(15.5, 16.5)],
            ],
            Self::Down => &[
                &[To(12.0, 4.5), To(12.0, 19.0)],
                &[To(5.5, 12.5), To(12.0, 19.0), To(18.5, 12.5)],
            ],
            Self::Expand => &[
                &[To(7.0, 8.5), To(12.0, 3.5), To(17.0, 8.5)],
                &[To(7.0, 15.5), To(12.0, 20.5), To(17.0, 15.5)],
            ],
            Self::File => &[SHEET],
            Self::Folder => &[FOLDER],
            Self::FolderOut => &[
                FOLDER,
                &[To(12.0, 16.5), To(12.0, 11.0)],
                &[To(9.0, 13.5), To(12.0, 10.5), To(15.0, 13.5)],
            ],
            // A clock whose rim turns back on itself.
            Self::History => &[
                &[Arc(12.5, 12.0, 8.5, -150.0, 150.0)],
                &[To(2.5, 7.5), To(5.1, 12.5), To(9.5, 9.0)],
                &[To(12.5, 7.5), To(12.5, 12.5), To(16.0, 14.5)],
            ],
            Self::Home => &[&[
                To(4.5, 10.0),
                To(12.0, 3.5),
                To(19.5, 10.0),
                To(19.5, 20.5),
                To(14.5, 20.5),
                To(14.5, 14.0),
                To(9.5, 14.0),
                To(9.5, 20.5),
                To(4.5, 20.5),
                To(4.5, 10.0),
            ]],
            Self::Image => &[
                &[
                    To(3.5, 3.5),
                    To(20.5, 3.5),
                    To(20.5, 20.5),
                    To(3.5, 20.5),
                    To(3.5, 3.5),
                ],
                &[
                    To(6.5, 17.0),
                    To(10.0, 12.5),
                    To(12.5, 15.5),
                    To(14.5, 13.0),
                    To(17.5, 17.0),
                    To(6.5, 17.0),
                ],
            ],
            Self::Link => &[
                &[
                    To(10.0, 17.0),
                    Arc(7.5, 12.0, 5.0, 90.0, 270.0),
                    To(10.0, 7.0),
                ],
                &[
                    To(14.0, 7.0),
                    Arc(16.5, 12.0, 5.0, -90.0, 90.0),
                    To(14.0, 17.0),
                ],
                &[To(8.5, 12.0), To(15.5, 12.0)],
            ],
            Self::Lock => &[
                LOCK_BODY,
                KEYHOLE,
                &[
                    To(7.5, 10.5),
                    Arc(12.0, 7.5, 4.5, 180.0, 360.0),
                    To(16.5, 10.5),
                ],
            ],
            Self::Map => &[
                &[
                    To(3.5, 5.5),
                    To(9.0, 3.5),
                    To(15.0, 5.5),
                    To(20.5, 3.5),
                    To(20.5, 18.5),
                    To(15.0, 20.5),
                    To(9.0, 18.5),
                    To(3.5, 20.5),
                    To(3.5, 5.5),
                ],
                &[To(9.0, 3.5), To(9.0, 18.5)],
                &[To(15.0, 5.5), To(15.0, 20.5)],
            ],
            Self::Merge => &[
                &[To(12.0, 3.0), To(12.0, 12.5), To(6.0, 20.5)],
                &[To(12.0, 12.5), To(18.0, 20.5)],
                &[To(8.0, 7.0), To(12.0, 3.0), To(16.0, 7.0)],
            ],
            Self::Model => &[
                &[
                    To(12.0, 3.0),
                    To(21.0, 8.0),
                    To(12.0, 13.0),
                    To(3.0, 8.0),
                    To(12.0, 3.0),
                ],
                &[To(3.0, 12.5), To(12.0, 17.5), To(21.0, 12.5)],
                &[To(3.0, 16.8), To(12.0, 21.8), To(21.0, 16.8)],
            ],
            // Dots, as circles no wider than their line.
            Self::More => &[
                &[Circle(12.0, 5.0, 0.7)],
                &[Circle(12.0, 12.0, 0.7)],
                &[Circle(12.0, 19.0, 0.7)],
            ],
            Self::Pencil => &[&[
                To(4.0, 20.0),
                To(5.0, 15.5),
                To(16.0, 4.5),
                To(19.5, 8.0),
                To(8.5, 19.0),
                To(4.0, 20.0),
            ]],
            Self::Person => &[
                &[Circle(12.0, 8.0, 3.8)],
                &[
                    To(4.5, 20.0),
                    Arc(9.5, 20.0, 5.0, 180.0, 270.0),
                    Arc(14.5, 20.0, 5.0, 270.0, 360.0),
                    To(4.5, 20.0),
                ],
            ],
            Self::Plus => &[
                &[To(12.0, 4.5), To(12.0, 19.5)],
                &[To(4.5, 12.0), To(19.5, 12.0)],
            ],
            Self::Refresh => &[
                &[Arc(12.0, 12.0, 8.5, 0.0, 318.0), To(20.5, 8.5)],
                &[To(20.5, 3.0), To(20.5, 8.5), To(15.0, 8.5)],
            ],
            Self::Right => &[
                &[To(4.5, 12.0), To(19.0, 12.0)],
                &[To(12.5, 5.5), To(19.0, 12.0), To(12.5, 18.5)],
            ],
            Self::Search => &[
                &[Circle(10.5, 10.5, 7.0)],
                &[To(15.5, 15.5), To(21.0, 21.0)],
            ],
            // A cogwheel: a rim with eight teeth around its hole.
            Self::Settings => &[
                &[Circle(12.0, 12.0, 3.0)],
                &[Circle(12.0, 12.0, 7.0)],
                &[To(19.0, 12.0), To(21.8, 12.0)],
                &[To(16.95, 16.95), To(18.9, 18.9)],
                &[To(12.0, 19.0), To(12.0, 21.8)],
                &[To(7.05, 16.95), To(5.1, 18.9)],
                &[To(5.0, 12.0), To(2.2, 12.0)],
                &[To(7.05, 7.05), To(5.1, 5.1)],
                &[To(12.0, 5.0), To(12.0, 2.2)],
                &[To(16.95, 7.05), To(18.9, 5.1)],
            ],
            Self::Sort => &[
                &[To(4.0, 6.5), To(20.0, 6.5)],
                &[To(4.0, 12.0), To(15.0, 12.0)],
                &[To(4.0, 17.5), To(10.0, 17.5)],
            ],
            Self::Trash => &[
                &[To(3.5, 6.0), To(20.5, 6.0)],
                &[To(9.0, 6.0), To(9.0, 3.5), To(15.0, 3.5), To(15.0, 6.0)],
                &[To(5.5, 6.0), To(5.5, 20.5), To(18.5, 20.5), To(18.5, 6.0)],
                &[To(10.0, 10.0), To(10.0, 16.5)],
                &[To(14.0, 10.0), To(14.0, 16.5)],
            ],
            Self::Undo => &[
                &[To(8.5, 4.5), To(3.5, 9.5), To(8.5, 14.5)],
                &[
                    To(3.5, 9.5),
                    Arc(15.0, 14.5, 5.0, 270.0, 450.0),
                    To(10.0, 19.5),
                ],
            ],
            Self::Unlock => &[
                LOCK_BODY,
                KEYHOLE,
                &[To(7.5, 10.5), Arc(12.0, 6.5, 4.5, 180.0, 345.0)],
            ],
            Self::Up => &[
                &[To(12.0, 19.5), To(12.0, 5.0)],
                &[To(5.5, 11.5), To(12.0, 5.0), To(18.5, 11.5)],
            ],
            Self::UpDown => &[
                &[To(7.5, 20.0), To(7.5, 4.5)],
                &[To(3.5, 8.5), To(7.5, 4.5), To(11.5, 8.5)],
                &[To(16.5, 4.0), To(16.5, 19.5)],
                &[To(12.5, 15.5), To(16.5, 19.5), To(20.5, 15.5)],
            ],
            Self::Warning => &[
                &[To(12.0, 3.5), To(22.0, 20.5), To(2.0, 20.5), To(12.0, 3.5)],
                &[To(12.0, 10.0), To(12.0, 14.5)],
                &[Circle(12.0, 17.3, 0.4)],
            ],
        }
    }

    /// Draws the icon into `rect`, centred on the largest square it holds.
    pub fn paint(self, painter: &egui::Painter, rect: egui::Rect, colour: Color32) {
        let side = rect.width().min(rect.height());
        let scale = side / GRID;
        let origin = rect.center() - egui::Vec2::splat(side / 2.0);
        let stroke = Stroke::new((LINE * scale).max(1.0), colour);
        for outline in self.outlines() {
            let points = points(outline)
                .into_iter()
                .map(|point| origin + point.to_vec2() * scale)
                .collect();
            painter.add(Shape::line(points, stroke));
        }
    }

    /// The icon among a button's contents, in the colour of the button's text.
    pub fn atom(self) -> egui::Atom<'static> {
        egui::Atom::paint(egui::Vec2::splat(SIZE), move |ui, args| {
            self.paint(ui.painter(), args.rect, args.fallback_text_color);
        })
    }

    /// The icon as a label `size` on a side.
    pub fn show(self, ui: &mut egui::Ui, size: f32, colour: Color32) -> egui::Response {
        let (rect, response) =
            ui.allocate_exact_size(egui::Vec2::splat(size), egui::Sense::hover());
        self.paint(ui.painter(), rect, colour);
        response
    }
}

/// The points of `outline`, with a point for every 15 degrees of an arc.
fn points(outline: &[Part]) -> Vec<Pos2> {
    let mut points = Vec::new();
    for part in outline {
        let (x, y, radius, from, to) = match *part {
            To(x, y) => {
                points.push(pos2(x, y));
                continue;
            }
            Arc(x, y, radius, from, to) => (x, y, radius, from, to),
            Circle(x, y, radius) => (x, y, radius, 0.0, 360.0),
        };
        let steps = ((to - from) / 15.0).ceil().max(1.0) as usize;
        for step in 0..=steps {
            let angle = (from + (to - from) * step as f32 / steps as f32).to_radians();
            points.push(pos2(x + radius * angle.cos(), y + radius * angle.sin()));
        }
    }
    points
}
