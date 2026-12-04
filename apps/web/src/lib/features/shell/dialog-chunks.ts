/**
 * Shared `LazyChunk` singletons for heavy shell dialogs (`SettingsDialog`,
 * `TemplatePicker`, `AuditDialog`, `ShareDialog`, `TrashDialog`, `PeopleDialog`,
 * `CopyToWorkspaceDialog`, `CategoryNameDialog`, and `DevReadout`), loaded on
 * first open and cached for the rest of the visit.
 */
import { LazyChunk } from '$lib/chunk-reload.svelte.ts';

export const settingsDialogChunk = new LazyChunk(() => import('./SettingsDialog.svelte'));
export const templatePickerChunk = new LazyChunk(() => import('./TemplatePicker.svelte'));
export const auditDialogChunk = new LazyChunk(() => import('./AuditDialog.svelte'));
export const shareDialogChunk = new LazyChunk(() => import('./ShareDialog.svelte'));
export const trashDialogChunk = new LazyChunk(() => import('./TrashDialog.svelte'));
export const peopleDialogChunk = new LazyChunk(() => import('./PeopleDialog.svelte'));
export const copyToWorkspaceDialogChunk = new LazyChunk(
  () => import('./CopyToWorkspaceDialog.svelte'),
);
export const categoryNameDialogChunk = new LazyChunk(() => import('./CategoryNameDialog.svelte'));
export const newOrganizationDialogChunk = new LazyChunk(
  () => import('./NewOrganizationDialog.svelte'),
);
export const devReadoutChunk = new LazyChunk(() => import('./DevReadout.svelte'));
export const shortcutsDialogBodyChunk = new LazyChunk(() => import('./ShortcutsDialogBody.svelte'));
