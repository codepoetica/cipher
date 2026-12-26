import type { HealthReport } from "$lib/types";

export class PetStore {
  health = $state<HealthReport | null>(null);
  panelOpen = $state(false);

  syncHealth(h: HealthReport | null) {
    this.health = h;
  }

  togglePanel() {
    this.panelOpen = !this.panelOpen;
  }
  openPanel() {
    this.panelOpen = true;
  }
  closePanel() {
    this.panelOpen = false;
  }
}

export const petStore = new PetStore();
