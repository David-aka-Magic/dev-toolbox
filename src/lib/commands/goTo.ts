import { isSettingsOpen } from '$lib/stores/settingsStore';
import { currentView } from '$lib/stores/viewStore';

export function goTo(view: string) {
  isSettingsOpen.set(false);
  currentView.set(view);
}
