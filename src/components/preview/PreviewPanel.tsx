import { useState, useEffect } from 'react';
import { X, ExternalLink, FileText, Image, FileType, Code, File } from 'lucide-react';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { useAppStore } from '../../stores/app-store';
import { InteractivePreview } from './InteractivePreview';

type FileTypeCategory = 'pdf' | 'image' | 'text' | 'office' | 'unknown';

function getFileCategory(path: string): FileTypeCategory {
  const ext = path.split('.').pop()?.toLowerCase() || '';
  if (ext === 'pdf') return 'pdf';
  if (['png', 'jpg', 'jpeg', 'gif', 'svg', 'webp', 'bmp', 'ico'].includes(ext)) return 'image';
  if (['txt', 'md', 'csv', 'json', 'xml', 'yaml', 'yml', 'toml', 'ini', 'log', 'html', 'css', 'js', 'ts', 'py', 'rs', 'go', 'java', 'c', 'cpp', 'h', 'sh', 'bash', 'sql', 'env'].includes(ext)) return 'text';
  if (['docx', 'xlsx', 'pptx', 'doc', 'xls', 'ppt'].includes(ext)) return 'office';
  return 'unknown';
}

// ─── PDF Preview ───

function PDFPreview({ path }: { path: string }) {
  const src = convertFileSrc(path);
  return (
    <iframe
      src={src}
      className="w-full flex-1 border-0 bg-white/30"
      title="PDF Preview"
    />
  );
}

// ─── Image Preview ───

function ImagePreview({ path }: { path: string }) {
  const src = convertFileSrc(path);
  return (
    <div className="flex-1 flex items-center justify-center p-4 overflow-auto">
      <img
        src={src}
        alt="Preview"
        className="max-w-full max-h-full object-contain rounded-lg shadow-sm"
      />
    </div>
  );
}

// ─── Text Preview ───

function TextPreview({ path }: { path: string }) {
  const [content, setContent] = useState<string>('');
  const [loading, setLoading] = useState(true);

  // eslint-disable-next-line react-hooks/set-state-in-effect -- intentional: loading state for data fetch
  useEffect(() => {
    setLoading(true);
    invoke<string>('read_file', { path, maxLines: 500 })
      .then((text) => {
        setContent(text);
        setLoading(false);
      })
      .catch((err) => {
        setContent(`读取失败: ${err}`);
        setLoading(false);
      });
  }, [path]);

  if (loading) {
    return (
      <div className="flex-1 flex items-center justify-center">
        <div className="thinking-dot" style={{ animationDelay: '0ms' }} />
        <div className="thinking-dot" style={{ animationDelay: '150ms' }} />
        <div className="thinking-dot" style={{ animationDelay: '300ms' }} />
      </div>
    );
  }

  return (
    <div className="flex-1 overflow-auto p-4">
      <pre className="text-xs text-gray-700 font-mono leading-relaxed whitespace-pre-wrap bg-white/30 rounded-xl p-4 border border-black/5">
        {content}
      </pre>
    </div>
  );
}

// ─── Office Preview (delegated to InteractivePreview) ───

// ─── Main Preview Panel ───

export default function PreviewPanel() {
  const previewFile = useAppStore((s) => s.previewFile);
  const setPreviewFile = useAppStore((s) => s.setPreviewFile);
  if (!previewFile) return null;

  const fileName = previewFile.split('/').pop() || previewFile;
  const category = getFileCategory(previewFile);

  const categoryIcon = {
    pdf: <FileText size={14} className="text-red-400" />,
    image: <Image size={14} className="text-purple-400" />,
    text: <Code size={14} className="text-emerald-400" />,
    office: <FileType size={14} className="text-blue-400" />,
    unknown: <File size={14} className="text-gray-400" />,
  }[category];

  return (
    <div className="flex-shrink-0 w-[42%] min-w-[300px] max-w-[600px] flex flex-col glass-preview rounded-2xl overflow-hidden preview-slide-in ml-2">
      {/* Header */}
      <div className="flex items-center gap-2 px-4 py-3 border-b border-white/30">
        {categoryIcon}
        <span className="text-sm font-medium text-gray-700 truncate flex-1">{fileName}</span>
        <button
          onClick={() => invoke('open_file', { path: previewFile })}
          className="p-1.5 rounded-lg hover:bg-white/30 text-gray-400 hover:text-gray-600 transition-colors"
          title="在外部打开"
        >
          <ExternalLink size={14} />
        </button>
        <button
          onClick={() => setPreviewFile(null)}
          className="p-1.5 rounded-lg hover:bg-white/30 text-gray-400 hover:text-gray-600 transition-colors"
          title="关闭预览"
        >
          <X size={14} />
        </button>
      </div>

      {/* Content */}
      <div className="flex-1 flex flex-col overflow-hidden">
        {category === 'pdf' && <PDFPreview path={previewFile} />}
        {category === 'image' && <ImagePreview path={previewFile} />}
        {category === 'text' && <TextPreview path={previewFile} />}
        {category === 'office' && <InteractivePreview file={previewFile} />}
        {category === 'unknown' && (
          <div className="flex-1 flex flex-col items-center justify-center gap-4 p-8">
            <File size={36} className="text-gray-300" />
            <p className="text-xs text-gray-400">无法预览此文件类型</p>
            <button
              onClick={() => invoke('open_file', { path: previewFile })}
              className="flex items-center gap-2 px-4 py-2 rounded-xl bg-gray-100 hover:bg-gray-200 text-gray-600 text-sm font-medium transition-colors"
            >
              <ExternalLink size={14} />
              在系统应用中打开
            </button>
          </div>
        )}
      </div>

      {/* Footer */}
      <div className="px-4 py-2 border-t border-white/30 text-[10px] text-gray-400/70 truncate">
        {previewFile}
      </div>
    </div>
  );
}
