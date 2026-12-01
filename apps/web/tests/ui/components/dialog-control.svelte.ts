export interface DialogControl {
  open: boolean;
}

export function makeDialogControl(initial = false): DialogControl {
  let open = $state(initial);
  return {
    get open() {
      return open;
    },
    set open(next: boolean) {
      open = next;
    },
  };
}
