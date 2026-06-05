import { useState, useEffect } from 'react';
import { FileText, Presentation, Table, ChevronRight } from 'lucide-react';
import { templateAPI, type TemplateMeta } from '../../lib/ipc';

interface Props {
  onSelect: (prompt: string) => void;
  disabled?: boolean;
}

const DOC_TYPE_ICON: Record<string, typeof FileText> = {
  pptx: Presentation,
  docx: FileText,
  xlsx: Table,
};

const DOC_TYPE_LABEL: Record<string, string> = {
  pptx: 'PPT',
  docx: 'Word',
  xlsx: 'Excel',
};

const DOC_TYPE_COLOR: Record<string, string> = {
  pptx: 'from-orange-400 to-red-500',
  docx: 'from-blue-400 to-blue-600',
  xlsx: 'from-green-400 to-emerald-600',
};

export default function TemplatePicker({ onSelect, disabled }: Props) {
  const [templates, setTemplates] = useState<TemplateMeta[]>([]);
  const [activeType, setActiveType] = useState<string | null>(null);

  useEffect(() => {
    templateAPI.list().then((index) => {
      setTemplates(index.templates);
    }).catch(() => {});
  }, []);

  if (templates.length === 0) return null;

  const docTypes = [...new Set(templates.map((t) => t.doc_type))];
  const filtered = activeType
    ? templates.filter((t) => t.doc_type === activeType)
    : templates;

  return (
    <div className="w-full max-w-lg">
      {/* Type filter tabs */}
      <div className="flex items-center gap-1.5 mb-3">
        <button
          onClick={() => setActiveType(null)}
          className={`px-3 py-1 rounded-full text-xs font-medium transition-colors ${
            activeType === null
              ? 'bg-gray-800 text-white'
              : 'bg-gray-100 text-gray-500 hover:bg-gray-200'
          }`}
        >
          全部
        </button>
        {docTypes.map((dt) => {
          const Icon = DOC_TYPE_ICON[dt] || FileText;
          return (
            <button
              key={dt}
              onClick={() => setActiveType(activeType === dt ? null : dt)}
              className={`px-3 py-1 rounded-full text-xs font-medium transition-colors flex items-center gap-1 ${
                activeType === dt
                  ? 'bg-gray-800 text-white'
                  : 'bg-gray-100 text-gray-500 hover:bg-gray-200'
              }`}
            >
              <Icon size={12} />
              {DOC_TYPE_LABEL[dt] || dt}
            </button>
          );
        })}
      </div>

      {/* Template cards */}
      <div className="grid grid-cols-2 gap-2">
        {filtered.map((tpl) => {
          const Icon = DOC_TYPE_ICON[tpl.doc_type] || FileText;
          const gradient = DOC_TYPE_COLOR[tpl.doc_type] || 'from-gray-400 to-gray-600';
          const prompt = `帮我做一个${tpl.name}${DOC_TYPE_LABEL[tpl.doc_type] || '文档'}`;

          return (
            <button
              key={tpl.id}
              onClick={() => !disabled && onSelect(prompt)}
              disabled={disabled}
              className="group flex items-center gap-3 px-3.5 py-3 rounded-xl border border-gray-100 bg-white hover:border-blue-200 hover:shadow-sm transition-all text-left disabled:opacity-40"
            >
              <div className={`w-8 h-8 rounded-lg bg-gradient-to-br ${gradient} flex items-center justify-center flex-shrink-0`}>
                <Icon size={14} className="text-white" />
              </div>
              <div className="flex-1 min-w-0">
                <div className="text-sm font-medium text-gray-700 truncate">
                  {tpl.name}
                </div>
                <div className="text-[10px] text-gray-400 truncate">
                  {tpl.description}
                </div>
              </div>
              <ChevronRight
                size={14}
                className="text-gray-300 group-hover:text-blue-400 transition-colors flex-shrink-0"
              />
            </button>
          );
        })}
      </div>
    </div>
  );
}
