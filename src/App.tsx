import { useState, useEffect } from 'react';
import ChatArea from './components/chat/ChatArea';
import Sidebar from './components/sidebar/Sidebar';
import SettingsPanel from './components/settings/SettingsPanel';
import PreviewPanel from './components/preview/PreviewPanel';
import { useAppStore, initAgentEventListener, initSessionPersistence } from './stores/app-store';

export default function App() {
  const [showSettings, setShowSettings] = useState(false);
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const previewFile = useAppStore((s) => s.previewFile);

  useEffect(() => {
    const cleanup = initAgentEventListener();
    initSessionPersistence();
    return cleanup;
  }, []);

  return (
    <div className="flex h-screen overflow-hidden text-gray-800">
      {/* macOS-style gradient background */}
      <div className="fixed inset-0 bg-gradient-to-br from-[#f0f2f5] via-[#e8ecf1] to-[#dde3eb] -z-10" />

      <Sidebar
        collapsed={sidebarCollapsed}
        onToggle={() => setSidebarCollapsed(!sidebarCollapsed)}
        onOpenSettings={() => setShowSettings(true)}
      />

      <main className="flex-1 flex flex-col min-w-0 p-2 pl-0">
        <div className="flex-1 glass rounded-2xl elevation-2 border border-white/60 flex flex-col overflow-hidden">
          <ChatArea />
        </div>
      </main>

      {previewFile && <PreviewPanel />}

      {showSettings && (
        <SettingsPanel onClose={() => setShowSettings(false)} />
      )}
    </div>
  );
}
