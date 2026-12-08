mod flutter;
mod rust;
mod typescript;

use std::{collections::BTreeMap, path::PathBuf};

use serde::Serialize;

use crate::{Error, Surface, ValidatedCatalog, validate::CheckedMessage};

fn json_bytes(value: &impl Serialize) -> Result<Vec<u8>, Error> {
    let mut bytes = serde_json::to_vec_pretty(value)?;
    bytes.push(b'\n');
    Ok(bytes)
}

impl ValidatedCatalog<'_> {
    fn projections(&self) -> impl Iterator<Item = (PathBuf, Option<&Surface>)> {
        std::iter::once((PathBuf::new(), None)).chain(
            self.catalog
                .surfaces
                .iter()
                .map(|(name, surface)| (PathBuf::from("surfaces").join(name), Some(surface))),
        )
    }

    fn projected_messages(&self, surface: Option<&Surface>) -> BTreeMap<&str, &CheckedMessage<'_>> {
        self.messages
            .iter()
            .filter_map(|(&key, message)| {
                surface
                    .is_none_or(|surface| surface.includes(key))
                    .then_some((key, message))
            })
            .collect()
    }
}
