// Fixed popups move to <body> so transformed virtual-list ancestors do not become
// their containing block. The action owns removal on destroy.

export function portal(node: HTMLElement) {
  document.body.append(node);
  return {
    destroy() {
      node.remove();
    },
  };
}
