import { everything, type ScopeSetting } from "./scope";

function copy(setting: ScopeSetting): ScopeSetting {
  return { ...setting, chosen: [...setting.chosen] };
}

export class ScopeFilters {
  /** The filter of every taxonomy and of every editor's axioms (View ▸ Filter); chosen ones name documents. */
  taxonomyScope: ScopeSetting = $state(everything());
  axiomScope: ScopeSetting = $state(everything());
  /** The filters single tool windows (by id) and editor tabs (by tab id) set for themselves. */
  toolScopes: Record<string, ScopeSetting> = $state({});
  tabScopes: Record<string, ScopeSetting> = $state({});

  tree(tool: string): ScopeSetting {
    return this.toolScopes[tool] ?? this.taxonomyScope;
  }

  axioms(tab: string): ScopeSetting {
    return this.tabScopes[tab] ?? this.axiomScope;
  }

  setTool(tool: string, setting: ScopeSetting) {
    this.toolScopes[tool] = copy(setting);
  }

  setTab(tab: string, setting: ScopeSetting) {
    this.tabScopes[tab] = copy(setting);
  }

  setAll(setting: ScopeSetting) {
    this.taxonomyScope = copy(setting);
    this.axiomScope = copy(setting);
    this.toolScopes = {};
    this.tabScopes = {};
  }
}
