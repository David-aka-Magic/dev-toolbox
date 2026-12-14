import { writable, get } from 'svelte/store';
import { browser } from '$app/environment';
import { savedList } from '$lib/data/savedList';

export interface KeyValue {
  key: string;
  value: string;
  enabled: boolean;
}

export interface ApiRequest {
  id: string;
  name: string;
  method: string;
  url: string;
  params: KeyValue[];
  headers: KeyValue[];
  body: string;
  bodyType: 'none' | 'json' | 'text' | 'form';
}

export interface ApiResponse {
  status: number;
  statusText: string;
  headers: Record<string, string>;
  body: string;
  time: number;
  size: number;
  error?: boolean;
}

export interface Collection {
  id: string;
  name: string;
  requests: ApiRequest[];
  expanded: boolean;
}

interface ApiState {
  activeRequest: ApiRequest | null;
  response: ApiResponse | null;
  collections: Collection[];
  history: ApiRequest[];
}

function generateId(): string {
  return Math.random().toString(36).substring(2, 15);
}

/** Body type for new requests, from the "Default Content-Type" setting. */
function getDefaultBodyType(): ApiRequest['bodyType'] {
  try {
    const stored = browser ? localStorage.getItem('app-settings') : null;
    const contentType = stored ? JSON.parse(stored).apiDefaultContentType : undefined;
    if (contentType === 'text/plain') return 'text';
    if (contentType === 'application/x-www-form-urlencoded') return 'form';
  } catch {
    // fall through to JSON
  }
  return 'json';
}

function createDefaultRequest(): ApiRequest {
  return {
    id: generateId(),
    name: '',
    method: 'GET',
    url: '',
    params: [{ key: '', value: '', enabled: true }],
    headers: [{ key: '', value: '', enabled: true }],
    body: '',
    bodyType: getDefaultBodyType(),
  };
}

function getMaxHistoryItems(): number {
  if (!browser) return 50;
  try {
    const stored = localStorage.getItem('app-settings');
    if (stored) {
      const settings = JSON.parse(stored);
      return settings.apiMaxHistoryItems || 50;
    }
  } catch (e) {}
  return 50;
}

function loadState(): ApiState {
  if (!browser) {
    return {
      activeRequest: createDefaultRequest(),
      response: null,
      collections: [],
      history: [],
    };
  }

  try {
    const saved = localStorage.getItem('apiTesterState');
    if (saved) {
      const parsed = JSON.parse(saved);
      return {
        activeRequest: parsed.activeRequest || createDefaultRequest(),
        response: null,
        collections: [],
        history: parsed.history || [],
      };
    }
  } catch (e) {
    console.error('Failed to load API tester state:', e);
  }

  return {
    activeRequest: createDefaultRequest(),
    response: null,
    collections: [],
    history: [],
  };
}

// The collections are kept in the app's database. The request being written and the
// history are this computer's own, so they stay here.
const isCollection = (c: unknown): c is Collection =>
  typeof (c as Collection)?.id === 'string' && Array.isArray((c as Collection).requests);

const collectionList = savedList<Collection>('api-collection', {
  legacy: { key: 'apiTesterState', read: (s) => ((s as ApiState)?.collections ?? []).filter(isCollection) },
});

function saveState(state: ApiState) {
  if (!browser) return;
  
  const maxHistory = getMaxHistoryItems();
  
  try {
    localStorage.setItem('apiTesterState', JSON.stringify({
      activeRequest: state.activeRequest,
      history: state.history.slice(0, maxHistory),
    }));
  } catch (e) {
    console.error('Failed to save API tester state:', e);
  }
}

function createApiStore() {
  const { subscribe, update } = writable<ApiState>(loadState());
  collectionList.subscribe((collections) => update((state) => ({ ...state, collections })));

  let saveTimeout: ReturnType<typeof setTimeout>;
  
  function debouncedSave() {
    clearTimeout(saveTimeout);
    saveTimeout = setTimeout(() => {
      saveState(get({ subscribe }));
    }, 500);
  }

  return {
    subscribe,

    createNewRequest() {
      update(state => {
        const newRequest = createDefaultRequest();
        return { ...state, activeRequest: newRequest, response: null };
      });
      debouncedSave();
    },

    setActiveRequest(request: ApiRequest) {
      update(state => ({ ...state, activeRequest: { ...request }, response: null }));
      debouncedSave();
    },

    updateActiveRequest(updates: Partial<ApiRequest>) {
      update(state => {
        if (!state.activeRequest) return state;
        return {
          ...state,
          activeRequest: { ...state.activeRequest, ...updates },
        };
      });
      debouncedSave();
    },

    setResponse(response: ApiResponse, saveToHistory: boolean = true) {
      update(state => {
        if (!saveToHistory || !state.activeRequest || !state.activeRequest.url) {
          return { ...state, response };
        }
        
        const maxHistory = getMaxHistoryItems();
        const historyEntry: ApiRequest = { ...state.activeRequest, id: generateId() };
        const history = [historyEntry, ...state.history.filter(h => h.url !== historyEntry.url)].slice(0, maxHistory);
        
        return { ...state, response, history };
      });
      debouncedSave();
    },

    createCollection(name: string) {
      collectionList.update((collections) => [...collections, { id: generateId(), name, requests: [], expanded: true }]);
    },

    deleteCollection(collectionId: string) {
      collectionList.update((collections) => collections.filter((c) => c.id !== collectionId));
    },

    renameCollection(collectionId: string, newName: string) {
      collectionList.update((collections) => collections.map((c) => (c.id === collectionId ? { ...c, name: newName } : c)));
    },

    toggleCollection(collectionId: string) {
      collectionList.update((collections) =>
        collections.map((c) => (c.id === collectionId ? { ...c, expanded: !c.expanded } : c)),
      );
    },

    saveRequestToCollection(collectionId: string, request: ApiRequest) {
      collectionList.update((collections) =>
        collections.map((c) =>
          c.id === collectionId ? { ...c, requests: [...c.requests, { ...request, id: generateId() }] } : c,
        ),
      );
    },

    deleteRequestFromCollection(collectionId: string, requestId: string) {
      collectionList.update((collections) =>
        collections.map((c) => (c.id === collectionId ? { ...c, requests: c.requests.filter((r) => r.id !== requestId) } : c)),
      );
    },

    clearHistory() {
      update(state => ({ ...state, history: [] }));
      debouncedSave();
    },
  };
}

export const apiStore = createApiStore();