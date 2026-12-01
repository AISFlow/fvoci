//! Making a body from the Markdown of a page or a row off the runtime, with the images
//! and files of the bundle that it links to.

use std::collections::HashMap;
use std::sync::Arc;

use fvoci_model::Body;

use super::super::bundle::{BundleEntry, resolve_relative_bundle_path};
use super::super::markdown::{
    AssetResolver, BodyContext, MarkdownNotice, ResolvedTarget, blocks_to_body, markdown_to_blocks,
};
use super::super::staged::StagedFile;
use super::{AssetLookup, is_csv_path, is_image_path, is_markdown_path};
use crate::app::files::stored_extension;
use crate::error::AppError;

pub(super) async fn convert_markdown_off_thread(
    md_text: String,
    base_dir: String,
    max_markdown_depth: usize,
    lookup: Arc<AssetLookup>,
    mut file_placeholders: HashMap<String, String>,
    mut staged_files: Vec<StagedFile>,
) -> Result<
    (
        Option<Body>,
        Vec<MarkdownNotice>,
        HashMap<String, String>,
        Vec<StagedFile>,
    ),
    AppError,
> {
    tokio::task::spawn_blocking(move || {
        let mut resolver = BundleAssetResolver {
            base_dir: &base_dir,
            lookup: &lookup,
            file_placeholders: &mut file_placeholders,
            staged_files: &mut staged_files,
        };
        let converted = markdown_to_blocks(
            &md_text,
            BodyContext::Document,
            max_markdown_depth,
            &mut resolver,
        )?;
        let body = blocks_to_body(converted.nodes)?;
        Ok((body, converted.notices, file_placeholders, staged_files))
    })
    .await
    .map_err(|error| AppError::internal(format_args!("markdown conversion task failed: {error}")))?
}

/// Resolves Markdown image and file links strictly against entries inside the validated bundle.
struct BundleAssetResolver<'a> {
    base_dir: &'a str,
    lookup: &'a AssetLookup,
    file_placeholders: &'a mut HashMap<String, String>,
    staged_files: &'a mut Vec<StagedFile>,
}

impl BundleAssetResolver<'_> {
    fn register_local_asset(&mut self, logical_path: &str, entry: &BundleEntry) -> String {
        if let Some(existing) = self.file_placeholders.get(logical_path) {
            return existing.clone();
        }
        let original_name = logical_path
            .rsplit('/')
            .next()
            .unwrap_or(logical_path)
            .to_owned();
        let ext = stored_extension(&original_name);
        let placeholder = format!("asset{:05}{ext}", self.staged_files.len() + 1);
        self.staged_files.push(StagedFile {
            placeholder: placeholder.clone(),
            original_name,
            entry: entry.clone(),
        });
        self.file_placeholders
            .insert(logical_path.to_owned(), placeholder.clone());
        placeholder
    }
}

impl AssetResolver for BundleAssetResolver<'_> {
    fn resolve_image(&mut self, dest: &str) -> ResolvedTarget {
        if super::super::bundle::has_url_scheme(dest.trim()) {
            return ResolvedTarget::ExternalUrl;
        }
        let Some(resolved) = resolve_relative_bundle_path(self.base_dir, dest) else {
            return ResolvedTarget::MissingLocal;
        };
        let Some(entry) = self.lookup.by_logical.get(resolved.as_str()) else {
            return ResolvedTarget::MissingLocal;
        };
        let file_id = self.register_local_asset(&resolved, entry);
        if is_image_path(&resolved) {
            ResolvedTarget::LocalImage { file_id }
        } else {
            ResolvedTarget::LocalFile { file_id }
        }
    }

    fn resolve_link(&mut self, dest: &str) -> ResolvedTarget {
        if super::super::bundle::has_url_scheme(dest.trim()) {
            return ResolvedTarget::ExternalUrl;
        }
        let Some(resolved) = resolve_relative_bundle_path(self.base_dir, dest) else {
            return ResolvedTarget::MissingLocal;
        };
        if let Some(block_id) = self.lookup.md_to_block_id.get(&resolved) {
            return ResolvedTarget::InternalReference {
                block_id: block_id.clone(),
            };
        }
        let Some(entry) = self.lookup.by_logical.get(resolved.as_str()) else {
            return ResolvedTarget::MissingLocal;
        };
        if is_markdown_path(&resolved) || is_csv_path(&resolved) {
            return ResolvedTarget::MissingLocal;
        }
        let file_id = self.register_local_asset(&resolved, entry);
        if is_image_path(&resolved) {
            ResolvedTarget::LocalImage { file_id }
        } else {
            ResolvedTarget::LocalFile { file_id }
        }
    }
}
