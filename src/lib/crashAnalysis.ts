// The report reader returns the last 300 rows, game logs up to 1200.
// Positions are relative to the displayed excerpt, never to the original file.
export interface Finding {
  title: string;
  advice: string;
  row: number;
  excerpt: string;
}

interface Rule {
  pattern: RegExp;
  title: string;
  advice: string;
  extra?: (line: string) => string;
  detail?: RegExp;
}

const rules: Rule[] = [
  {
    pattern: /\bOutOfMemoryError:\s*(?:Java heap space|GC overhead limit exceeded)\b/i,
    title: 'Java 堆内存不足',
    advice: '在「设置 → 启动」开启自动分配内存，或在系统内存充足时适当提高上限。如果该版本单独设置过内存，先检查版本设置里的数值。'
  },
  {
    pattern: /\b(?:Could not reserve enough space for (?:\d+[kmg]? )?object heap|Native memory allocation .{0,80}failed|There is insufficient memory for the Java Runtime Environment to continue)\b/i,
    title: 'Java 无法向系统申请内存',
    advice: '先关闭占用内存较多的程序，检查是否使用了 64 位 Java。若手动分配了很大的内存，可先调低上限再试。'
  },
  {
    pattern: /\bOutOfMemoryError:\s*(?:Direct buffer memory|Cannot reserve .{0,48}direct buffer memory|Metaspace|Compressed class space)\b/i,
    title: 'Java 堆外内存分配失败',
    advice: '检查附加 JVM 参数里是否限制了直接内存或元空间。记下原值，撤销近期调整后重试。单独加大游戏堆内存可能无效。'
  },
  {
    pattern: /\b(?:UnsupportedClassVersionError|Unsupported (?:class file )?major(?:\.minor)? version \d+|has been compiled by a more recent version of the Java Runtime)\b/i,
    title: 'Java 类文件版本不兼容',
    extra: javaClassHint,
    advice: '在「设置 → Java」核对该游戏版本推荐的运行时，检查版本设置中是否指定了其他 Java。若问题出现在添加 Mod 后，请核对 Mod 与加载器支持的游戏版本。'
  },
  {
    pattern: /\b(?:Incompatible mods? found|Missing or unsupported mandatory dependencies|MissingModsException|ModResolutionException|Mod resolution failed|Found incompatible mods)\b/i,
    detail: /\b(?:requires .{1,350}(?:which is missing|not installed|wrong version|but only|but a different version)|is incompatible with .{1,250}(?:present|installed)|Actual version: .{0,24}MISSING)\b/i,
    title: 'Mod 依赖未满足或版本冲突',
    advice: '查看下方原文中的 Mod 名和版本范围，在「Mod 管理」核对已启用的版本。缺少前置 Mod 时安装匹配当前加载器的版本，冲突时可先停用最近添加的 Mod 再试。'
  },
  {
    pattern: /\b(?:DuplicateModsFoundException|DuplicateModsException|Found duplicate mods|Duplicate mods found|Duplicate mod IDs? found|Found duplicate Mod ID)\b/i,
    title: '发现重复的 Mod',
    advice: '在「Mod 管理」核对报告列出的同一 Mod 的多个副本。保留适配当前游戏和加载器的版本，先停用其余副本，再尝试启动。'
  },
  {
    pattern: /\b(?:GLFW error 6554[23]\b|GLFW_(?:API|VERSION)_UNAVAILABLE|WGL: (?:The driver does not appear to support OpenGL|Failed to create OpenGL context)|Pixel format not accelerated|Failed to create (?:an? )?OpenGL context)\b/i,
    title: 'OpenGL 图形环境不可用',
    advice: '检查 Windows 为游戏使用的显卡与驱动，确认显卡支持游戏要求的 OpenGL 版本。可从显卡厂商获取匹配的驱动。若在远程桌面中运行，请在本机重试。'
  }
];

function javaClassHint(line: string) {
  const major = /\bclass file (?:major )?version (\d{2,3})(?:\.0)?\b/i.exec(line)?.[1];
  if (!major || Number(major) < 52 || Number(major) > 70) return '';
  return '类文件版本 ' + major + ' 对应 Java ' + (Number(major) - 44) + '。';
}

export function analyzeCrash(rows: readonly string[]): Finding[] {
  const findings: Finding[] = [];
  const found = new Map<Rule, Finding>();
  for (let i = 0; i < rows.length; i++) {
    // Bound work for malformed logs. Do not scan an entire dump on each polling tick.
    const line = rows[i].slice(0, 8192);
    for (const rule of rules) {
      const previous = found.get(rule);
      if (previous && !rule.detail) continue;
      // Loader headers often precede a more useful line naming the actual mod.
      const detail = rule.detail && /\bMod\b/i.test(line) ? rule.detail.exec(line) : null;
      const match = detail || (!previous && rule.pattern.exec(line));
      if (!match) continue;
      const start = Math.max(0, match.index - (detail ? 255 : 75));
      const end = Math.min(line.length, Math.max(start + 360, match.index + match[0].length));
      const excerpt = (start ? '…' : '') + line.slice(start, end).trim() + (end < rows[i].length ? '…' : '');
      const finding = {
        title: rule.title,
        advice: (rule.extra?.(line) ?? '') + rule.advice,
        row: i + 1,
        excerpt
      };
      if (previous) Object.assign(previous, finding);
      else {
        findings.push(finding);
        found.set(rule, finding);
      }
    }
  }
  return findings;
}
