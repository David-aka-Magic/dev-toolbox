import { get } from 'svelte/store';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { Playlist } from '$lib/stores/playlistStore';
import { sortConfig } from '$lib/stores/viewModeStore';

export type MediaType = 'image' | 'video' | 'audio' | 'pdf';

const WINDOW_SIZES: Record<MediaType, { width: number; height: number }> = {
  image: { width: 1200, height: 800 },
  video: { width: 1200, height: 800 },
  audio: { width: 900, height: 480 },
  pdf: { width: 1000, height: 900 },
};

/** Plays a playlist from the start. */
export function openPlaylist(playlist: Playlist) {
  const [first] = playlist.songs;
  if (first) return openMediaInNewWindow(first.path, first.name, 'audio', playlist.id);
}

/** Opens a picture straight in the picture editor. */
export const openImageEditor = (filePath: string, fileName: string) => openMediaInNewWindow(filePath, fileName, 'image', '', true);

/** Opens a sound file straight in the sound editor. */
export const openAudioEditor = (filePath: string, fileName: string) => openMediaInNewWindow(filePath, fileName, 'audio', '', true);

/** Opens a video straight in the video editor. */
export const openVideoEditor = (filePath: string, fileName: string) => openMediaInNewWindow(filePath, fileName, 'video', '', true);

export async function openMediaInNewWindow(filePath: string, fileName: string, type: MediaType, playlistId = '', edit = false) {
  try {
    // Create a unique label for the window
    const label = `media-viewer-${Date.now()}`;
    
    // Encode the data to pass to the new window
    const sort = get(sortConfig);
    const params = new URLSearchParams({
      filePath,
      fileName,
      type,
      // So that next and previous go in the order the file explorer shows.
      sortField: sort.field,
      sortDirection: sort.direction,
      playlist: playlistId,
      edit: edit ? '1' : ''
    });
    
    // Create new window
    const webview = new WebviewWindow(label, {
      url: `/media-viewer?${params.toString()}`,
      title: fileName,
      ...WINDOW_SIZES[type],
      center: true,
      resizable: true,
      // It draws its own title bar, in the app's theme.
      decorations: false,
      transparent: false,
      // Lets the page handle dragging, for changing the order of a playlist.
      dragDropEnabled: false
    });

    console.log('Creating media viewer window for:', fileName);

    // Optional: Wait for window to be ready
    webview.once('tauri://created', () => {
      console.log('Media viewer window created successfully');
    });

    // Handle errors
    webview.once('tauri://error', (e) => {
      console.error('Error creating media viewer window:', e);
    });
    
    return webview;
  } catch (error) {
    console.error('Failed to create window:', error);
    alert('Failed to open media viewer: ' + error);
    throw error;
  }
}