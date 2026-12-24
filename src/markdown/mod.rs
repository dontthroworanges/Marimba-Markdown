//! The Markdown dialect of SharePoint Knowledge Base pages.

mod images;
mod import;
mod model;
mod pandoc;
mod parse;
mod prose;
mod restyle;
mod serialize;
mod structure;
#[cfg(test)]
mod tests;

pub use images::{Switched, switch_pictures, switched, switch_pictures_in_source};
pub use import::from_pandoc;
pub use model::*;
pub use pandoc::{
    API_VERSION as PANDOC_API_VERSION, About, DiagramFile, ExportFormat, PictureFile, Place, about,
    diagrams, is_language_tag, is_video,
    pictures,
    places, to_pandoc,
};
pub use parse::{headings, merge_inlines as merge, parse};
pub use prose::prose;
pub use structure::{Part, Placed, structure};
pub use restyle::restyle_headings;
pub use serialize::serialize;

