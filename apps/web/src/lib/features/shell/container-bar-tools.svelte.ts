/**
 * Container-specific tools shown in `TopBar` when a wiki, course, or diary is
 * open, plus the narrow-pane (`bar-menu`) menu builder shared across boards,
 * wikis, courses, and diaries.
 *
 * Lives in `features/shell/` with zero imports from `features/{course,wiki,diary}`
 * so feature boundaries remain strict.
 */
import ClipboardCheckIcon from '@lucide/svelte/icons/clipboard-check';
import InfoIcon from '@lucide/svelte/icons/info';
import KeyboardIcon from '@lucide/svelte/icons/keyboard';
import PencilIcon from '@lucide/svelte/icons/pencil';
import PrinterIcon from '@lucide/svelte/icons/printer';
import Redo2Icon from '@lucide/svelte/icons/redo-2';
import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
import Share2Icon from '@lucide/svelte/icons/share-2';
import Trash2Icon from '@lucide/svelte/icons/trash-2';
import Undo2Icon from '@lucide/svelte/icons/undo-2';
import UsersIcon from '@lucide/svelte/icons/users';
import { SvelteMap } from 'svelte/reactivity';

import type { MenuAction } from '$lib/components/menu/actions.ts';
import { m } from '$lib/i18n/paraglide/messages.js';
import type { Workspace } from '$lib/state/workspace.svelte.ts';

import { exportActions } from './container-export.ts';

function printAction(onPrint: (() => void) | undefined, separated: boolean): MenuAction {
  return {
    id: 'print',
    label: m.shell_print_pdf(),
    icon: PrinterIcon,
    separated,
    afterClose:
      onPrint ??
      (() => {
        if (typeof window !== 'undefined') window.print();
      }),
  };
}

export interface ContainerBarShareTool {
  readonly testId: 'share-wiki' | 'share-course';
  readonly label: string;
  readonly onOpen: () => void;
}

export interface ContainerBarTrashTool {
  readonly testId: 'open-page-trash' | 'open-unit-trash';
  readonly narrowId: 'page-trash' | 'unit-trash';
  readonly label: string;
  readonly onOpen: () => void;
}

export interface ContainerBarMenuTool {
  readonly testId: 'wiki-menu' | 'course-menu' | 'diary-menu';
  readonly title: string;
  readonly label: string;
  readonly actions: readonly MenuAction[];
}

export interface ContainerBarTools {
  readonly share?: ContainerBarShareTool | undefined;
  readonly trash?: ContainerBarTrashTool | undefined;
  readonly menu?: ContainerBarMenuTool | undefined;
}

type ToolsGetter = () => ContainerBarTools | undefined;

const workspaceIds = new WeakMap<Workspace, number>();
let nextWorkspaceId = 0;

function slotKey(workspace: Workspace, containerId: string): string {
  let id = workspaceIds.get(workspace);
  if (id === undefined) {
    id = ++nextWorkspaceId;
    workspaceIds.set(workspace, id);
  }
  return `${id}:${containerId}`;
}

/**
 * Created at module load time outside any `$derived` or template so a `TopBar`
 * reading `containerBarToolsOf` before a container page's `$effect` runs still
 * tracks the slot and updates as soon as tools are registered.
 */
const toolsBySlot = new SvelteMap<string, ToolsGetter>();

/**
 * Registers reactive container-bar tools for `(workspace, containerId)` and
 * returns a teardown callback that removes the registration if still current.
 */
export function registerContainerBarTools(
  workspace: Workspace,
  containerId: string,
  tools: ToolsGetter,
): () => void {
  const key = slotKey(workspace, containerId);
  toolsBySlot.set(key, tools);
  return () => {
    if (toolsBySlot.get(key) === tools) toolsBySlot.delete(key);
  };
}

/** Reads the active container-bar tools registered for `(workspace, containerId)`. */
export function containerBarToolsOf(
  workspace: Workspace,
  containerId: string | undefined,
): ContainerBarTools | undefined {
  if (!containerId) return undefined;
  return toolsBySlot.get(slotKey(workspace, containerId))?.();
}

/** Builds container-bar tools for an open wiki. */
export function wikiBarTools(options: {
  title: string;
  canEdit: boolean;
  canManage: boolean;
  workspace?: Workspace | undefined;
  containerId?: string | undefined;
  joinable?: boolean | undefined;
  onShare: () => void;
  onTrash: () => void;
  onEdit: () => void;
  onDelete: () => void;
  onPrint?: (() => void) | undefined;
}): ContainerBarTools {
  const {
    title,
    canEdit,
    canManage,
    workspace,
    containerId,
    joinable,
    onShare,
    onTrash,
    onEdit,
    onDelete,
    onPrint,
  } = options;
  const exporting =
    workspace && containerId && !joinable
      ? exportActions(workspace, { id: containerId, kind: 'wiki' }, canManage)
      : [];
  const actions: MenuAction[] = [
    ...(canManage
      ? [
          {
            id: 'edit-wiki',
            label: m.wiki_settings_title(),
            icon: PencilIcon,
            afterClose: onEdit,
          },
        ]
      : []),
    ...exporting,
    printAction(onPrint, canManage && exporting.length === 0),
    ...(canManage
      ? [
          {
            id: 'delete-wiki',
            label: m.shell_delete_wiki(),
            icon: Trash2Icon,
            destructive: true,
            separated: true,
            afterClose: onDelete,
          },
        ]
      : []),
  ];
  return {
    share: {
      testId: 'share-wiki',
      label: canManage ? m.shell_share() : m.share_members_title(),
      onOpen: onShare,
    },
    trash: canEdit
      ? {
          testId: 'open-page-trash',
          narrowId: 'page-trash',
          label: m.wiki_trash(),
          onOpen: onTrash,
        }
      : undefined,
    menu: {
      testId: 'wiki-menu',
      title,
      label: m.wiki_menu({ title }),
      actions,
    },
  };
}

interface CourseBarOptions {
  title: string;
  canEdit: boolean;
  canManage: boolean;
  workspace?: Workspace | undefined;
  containerId?: string | undefined;
  joinable?: boolean | undefined;
  onShare?: (() => void) | undefined;
  onTrash: () => void;
  onNewMeeting?: (() => void) | undefined;
  onNewExam?: (() => void) | undefined;
  onEdit: () => void;
  onDelete: () => void;
  onPrint?: (() => void) | undefined;
}

function courseMenuActions(options: CourseBarOptions): MenuAction[] {
  const {
    canEdit,
    canManage,
    workspace,
    containerId,
    joinable,
    onNewMeeting,
    onNewExam,
    onEdit,
    onDelete,
    onPrint,
  } = options;
  const making: MenuAction[] = [];
  if (canEdit && onNewMeeting) {
    making.push({
      id: 'add-meeting',
      label: m.course_menu_new_meeting(),
      icon: UsersIcon,
      afterClose: onNewMeeting,
    });
  }
  if (canEdit && onNewExam) {
    making.push({
      id: 'add-exam',
      label: m.course_exams_new(),
      icon: ClipboardCheckIcon,
      afterClose: onNewExam,
    });
  }
  const editing: MenuAction[] = canManage
    ? [
        {
          id: 'edit-course',
          label: m.course_settings_title(),
          icon: PencilIcon,
          separated: making.length > 0,
          afterClose: onEdit,
        },
      ]
    : [];
  const hasAbove = making.length > 0 || editing.length > 0;
  const exporting =
    workspace && containerId && !joinable
      ? exportActions(workspace, { id: containerId, kind: 'course' }, hasAbove)
      : [];
  const deleting: MenuAction[] = canManage
    ? [
        {
          id: 'delete-course',
          label: m.shell_delete_course(),
          icon: Trash2Icon,
          destructive: true,
          separated: true,
          afterClose: onDelete,
        },
      ]
    : [];
  return [
    ...making,
    ...editing,
    ...exporting,
    printAction(onPrint, hasAbove && exporting.length === 0),
    ...deleting,
  ];
}

/** Builds container-bar tools for an open course. */
export function courseBarTools(options: CourseBarOptions): ContainerBarTools {
  const { title, canEdit, canManage, onShare, onTrash } = options;
  return {
    share: onShare
      ? {
          testId: 'share-course',
          label: canManage ? m.shell_share() : m.share_members_title(),
          onOpen: onShare,
        }
      : undefined,
    trash: canEdit
      ? {
          testId: 'open-unit-trash',
          narrowId: 'unit-trash',
          label: m.course_trash(),
          onOpen: onTrash,
        }
      : undefined,
    menu: {
      testId: 'course-menu',
      title,
      label: m.course_menu({ title }),
      actions: courseMenuActions(options),
    },
  };
}

/** Builds container-bar tools for an open diary. */
export function diaryBarTools(options: {
  title: string;
  workspace?: Workspace | undefined;
  containerId?: string | undefined;
  onRename: () => void;
  onTrash: () => void;
  onDelete: () => void;
  onPrint?: (() => void) | undefined;
}): ContainerBarTools {
  const { title, workspace, containerId, onRename, onTrash, onDelete, onPrint } = options;
  const label = m.diary_menu({ title });
  const exporting =
    workspace && containerId
      ? exportActions(workspace, { id: containerId, kind: 'diary' }, true)
      : [];
  return {
    menu: {
      testId: 'diary-menu',
      title: label,
      label,
      actions: [
        { id: 'rename', label: m.diary_rename(), icon: PencilIcon, afterClose: onRename },
        {
          id: 'trash',
          label: m.diary_restore_deleted(),
          icon: RotateCcwIcon,
          afterClose: onTrash,
        },
        ...exporting,
        printAction(onPrint, exporting.length === 0),
        {
          id: 'delete',
          label: m.shell_delete_diary(),
          icon: Trash2Icon,
          destructive: true,
          separated: true,
          afterClose: onDelete,
        },
      ],
    },
  };
}

/** Folds registered container-bar tools into `TopBar`'s narrow-pane `bar-menu`. */
export function narrowContainerActions(tools: ContainerBarTools | undefined): MenuAction[] {
  if (!tools) return [];
  const list: MenuAction[] = [];
  if (tools.share) {
    const { label, onOpen } = tools.share;
    list.push({ id: 'share', label, icon: Share2Icon, separated: true, afterClose: onOpen });
  }
  if (tools.trash) {
    const { narrowId, label, onOpen } = tools.trash;
    list.push({ id: narrowId, label, icon: Trash2Icon, separated: true, afterClose: onOpen });
  }
  if (tools.menu && tools.menu.actions.length > 0) {
    tools.menu.actions.forEach((action, index) => {
      list.push(index === 0 ? { ...action, separated: true } : action);
    });
  }
  return list;
}

/** Builds the complete narrow-pane `bar-menu` action list for `TopBar`. */
export function buildTopBarNarrowActions(options: {
  workspace: Workspace;
  starLine: MenuAction | undefined;
  descriptionLabel: string | undefined;
  onDescribe: () => void;
  canShareBoard: boolean;
  onShareBoard: () => void;
  canRestoreCards: boolean;
  onOpenCardTrash: () => void;
  containerTools: ContainerBarTools | undefined;
  onOpenShortcuts?: (() => void) | undefined;
}): MenuAction[] {
  const {
    workspace,
    starLine,
    descriptionLabel,
    onDescribe,
    canShareBoard,
    onShareBoard,
    canRestoreCards,
    onOpenCardTrash,
    containerTools,
    onOpenShortcuts,
  } = options;
  const list: MenuAction[] = [
    {
      id: 'undo',
      label: m['UndoRedoHotKeys.canUndo'](),
      icon: Undo2Icon,
      disabled: !workspace.canUndo,
      run: () => void workspace.undoLast(),
    },
    {
      id: 'redo',
      label: m['UndoRedoHotKeys.canRedo'](),
      icon: Redo2Icon,
      disabled: !workspace.canRedo,
      run: () => void workspace.redoLast(),
    },
  ];
  if (starLine) list.push({ ...starLine, separated: true });
  if (descriptionLabel !== undefined) {
    list.push({
      id: 'description',
      label: descriptionLabel,
      icon: InfoIcon,
      separated: true,
      run: onDescribe,
    });
  }
  if (canShareBoard) {
    list.push({
      id: 'share',
      label: m.shell_share(),
      icon: Share2Icon,
      separated: true,
      afterClose: onShareBoard,
    });
  }
  if (canRestoreCards) {
    list.push({
      id: 'card-trash',
      label: m.shell_trash_cards(),
      icon: Trash2Icon,
      separated: true,
      run: onOpenCardTrash,
    });
  }
  list.push(...narrowContainerActions(containerTools));
  if (onOpenShortcuts) {
    list.push({
      id: 'shortcuts',
      label: m.shell_shortcuts(),
      icon: KeyboardIcon,
      separated: true,
      afterClose: onOpenShortcuts,
    });
  }
  return list;
}
