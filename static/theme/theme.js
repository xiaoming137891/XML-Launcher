/* ============================================================================
 * XML · 皮肤主题控制（独立脚本，不依赖任何业务代码）
 * ----------------------------------------------------------------------------
 * 能力：
 *   - 6 套地形主题与 10 套经典预设，独立的列表密度和液态玻璃偏好
 *   - 跟随系统 / 手动浅色深色
 *   - 全局背景图（4 种填充模式）、头像与图标自定义
 *   - 皮肤模板的保存 / 应用 / 删除
 *   - 配置持久化：优先写入启动器数据目录 ui-theme.json，失败时回退 localStorage
 *   - WebView2 不支持 backdrop-filter 时自动降级为纯色面板
 *
 * 对外接口：window.XiaomingTheme
 * ========================================================================== */
(function () {
  'use strict';

  var STORAGE_KEY = 'xiaoming-ui-theme-v1';
  var MAX_TEMPLATES = 12;
  var MAX_BG_BYTES = 12 * 1024 * 1024;
  var MAX_ICON_BYTES = 4 * 1024 * 1024;
  var ICON_SLOTS = [
    'avatar',
    'primary',
    'side1',
    'side2',
    'side3',
    'side4',
    'side5',
    'side6',
    'side7',
    'side8',
    'tab1',
    'tab2',
    'tab3',
    'tab4',
    'tab5',
    'tab6'
  ];

  /* -------------------------------------------------------------------------
   * 预设定义
   * 每个预设都包含 light / dark 两套配色，用于支持跟随系统与手动切换。
   * ----------------------------------------------------------------------- */
  var GLASS_PRESETS = {
    'pure-white': {
      name: '纯净白玻璃',
      defaults: { blur: 18, opacity: 0.56, tint: '#ffffff', tintOpacity: 0.06, border: 0.18 },
      light: {
        base: '#dfe8f2',
        panelRgb: [255, 255, 255],
        borderRgb: [15, 25, 40],
        text: '#1b2331',
        dim: '#59657a',
        primary: '#2f7fe0'
      },
      dark: {
        base: '#151a26',
        panelRgb: [82, 92, 116],
        borderRgb: [255, 255, 255],
        text: '#eef2fb',
        dim: '#aab4ca',
        primary: '#6cb4ff'
      }
    },
    'deep-space': {
      name: '深空黑玻璃',
      defaults: { blur: 24, opacity: 0.58, tint: '#050912', tintOpacity: 0.24, border: 0.18 },
      light: {
        base: '#dbe3ee',
        panelRgb: [240, 244, 250],
        borderRgb: [12, 20, 34],
        text: '#1a2230',
        dim: '#596578',
        primary: '#2f7fe0'
      },
      dark: {
        base: '#080b12',
        panelRgb: [16, 20, 30],
        borderRgb: [255, 255, 255],
        text: '#e8edf7',
        dim: '#9aa4b8',
        primary: '#5aa9ff'
      }
    },
    'ice-blue': {
      name: '冰蓝玻璃',
      defaults: { blur: 20, opacity: 0.5, tint: '#cfeaff', tintOpacity: 0.1, border: 0.2 },
      light: {
        base: '#d9eaf7',
        panelRgb: [228, 244, 255],
        borderRgb: [18, 62, 92],
        text: '#123347',
        dim: '#426880',
        primary: '#147fbf'
      },
      dark: {
        base: '#0b1822',
        panelRgb: [26, 52, 70],
        borderRgb: [170, 220, 255],
        text: '#e6f4ff',
        dim: '#9cc4dd',
        primary: '#57c7ff'
      }
    },
    amethyst: {
      name: '紫晶玻璃',
      defaults: { blur: 22, opacity: 0.55, tint: '#1a0f2e', tintOpacity: 0.2, border: 0.18 },
      light: {
        base: '#e9e2f6',
        panelRgb: [245, 240, 255],
        borderRgb: [62, 38, 96],
        text: '#2c1d45',
        dim: '#6b5c85',
        primary: '#7a4fe0'
      },
      dark: {
        base: '#100c19',
        panelRgb: [44, 30, 66],
        borderRgb: [200, 170, 255],
        text: '#f0e9ff',
        dim: '#b6a6d4',
        primary: '#a98bff'
      }
    },
    'minimal-clear': {
      name: '极简透明玻璃',
      defaults: { blur: 12, opacity: 0.3, tint: '#0b0f18', tintOpacity: 0.12, border: 0.12 },
      light: {
        base: '#e1e7f0',
        panelRgb: [255, 255, 255],
        borderRgb: [20, 30, 50],
        text: '#1b2433',
        dim: '#5e6a7d',
        primary: '#2e78d6'
      },
      dark: {
        base: '#0d1016',
        panelRgb: [26, 30, 42],
        borderRgb: [255, 255, 255],
        text: '#e9edf6',
        dim: '#a3adc2',
        primary: '#6fb6ff'
      }
    }
  };

  var SOLID_PRESETS = {
    // 内置模板只提供双色配色，保留个人背景、图标和字体，不占用快照名额。
    'spruce': {
      name: '云杉林', featured: true,
      light: { base: '#e4f0e9', panel: '#f6fcf8', text: '#15332b', dim: '#425e54', primary: '#116143' },
      dark: { base: '#101d1a', panel: '#192e27', text: '#e5f4ed', dim: '#b0cfc2', primary: '#71dcaf' }
    },
    'terracotta': {
      name: '赤陶峡谷', featured: true,
      light: { base: '#f5e9df', panel: '#fff9f3', text: '#39231b', dim: '#684f41', primary: '#914022' },
      dark: { base: '#211713', panel: '#34231c', text: '#fbf1e6', dim: '#d5b8a5', primary: '#ffad82' }
    },
    'prismarine': {
      name: '海晶石', featured: true,
      light: { base: '#def0f1', panel: '#f4fcfd', text: '#143039', dim: '#375967', primary: '#046070' },
      dark: { base: '#0b1b24', panel: '#13313a', text: '#e3f7fa', dim: '#a5cbd2', primary: '#6cdae5' }
    },
    'cherry': {
      name: '樱花谷', featured: true,
      light: { base: '#f9e9ef', panel: '#fff8fb', text: '#39202e', dim: '#694859', primary: '#94345b' },
      dark: { base: '#22131f', panel: '#362032', text: '#fcebf6', dim: '#dcb7cc', primary: '#ffa4cd' }
    },
    'end-city': {
      name: '末地城', featured: true,
      light: { base: '#ece8f7', panel: '#faf8ff', text: '#2b2242', dim: '#564b73', primary: '#5e44a8' },
      dark: { base: '#1d172b', panel: '#2b2441', text: '#f4edff', dim: '#c5bcdf', primary: '#c1a8ff' }
    },
    'lapis': {
      name: '青金矿', featured: true,
      light: { base: '#e3edfa', panel: '#f6faff', text: '#142c4a', dim: '#415675', primary: '#1a519b' },
      dark: { base: '#111b2c', panel: '#192941', text: '#e7f1ff', dim: '#b3cae7', primary: '#90c0ff' }
    },
    'pure-white': {
      name: '纯白',
      light: { base: '#e9edf4', panel: '#ffffff', text: '#1b2430', dim: '#5b6676', primary: '#2f7fe0' },
      dark: { base: '#171a22', panel: '#232732', text: '#e9edf5', dim: '#9aa4b5', primary: '#6cb4ff' }
    },
    'deep-gray': {
      name: '深灰',
      light: { base: '#e6e9ef', panel: '#f2f4f7', text: '#202733', dim: '#5c6675', primary: '#2f7fe0' },
      dark: { base: '#121419', panel: '#282b34', text: '#e8ebf2', dim: '#9aa1b0', primary: '#6fb0f5' }
    },
    'ice-blue': {
      name: '冰蓝',
      light: { base: '#e0effa', panel: '#eef8ff', text: '#123347', dim: '#48708a', primary: '#1780c0' },
      dark: { base: '#0d1a24', panel: '#1b3141', text: '#e4f3ff', dim: '#9ac2db', primary: '#5cc4f5' }
    },
    purple: {
      name: '紫调',
      light: { base: '#ece6f8', panel: '#f7f3ff', text: '#2b1d45', dim: '#6b5c86', primary: '#7a4fe0' },
      dark: { base: '#130f1d', panel: '#2a203e', text: '#f0e9ff', dim: '#b3a6cd', primary: '#a98bff' }
    },
    'pure-black': {
      name: '纯黑',
      light: { base: '#e8eaee', panel: '#f6f7f9', text: '#111318', dim: '#555c68', primary: '#2f7fe0' },
      dark: { base: '#000000', panel: '#0e1014', text: '#e8ebf1', dim: '#8f97a6', primary: '#6fb0f5' }
    }
  };

  /* -------------------------------------------------------------------------
   * 工具函数
   * ----------------------------------------------------------------------- */
  function clamp(value, min, max) {
    var n = Number(value);
    if (!isFinite(n)) n = min;
    return Math.min(max, Math.max(min, n));
  }

  function validHexColor(value) {
    return /^#[0-9a-fA-F]{6}$/.test(String(value || '')) ? String(value) : '';
  }

  function sanitizeFontFamily(value) {
    var text = String(value || '').trim().slice(0, 120);
    if (!text) return '';
    // 只允许常见的字体名称字符，避免把任意 CSS 注入到变量里
    return /^[\w\s,'"\-.一-龥]+$/.test(text) ? text : '';
  }

  function validWeight(value) {
    var n = Number(value);
    return [300, 400, 500, 600, 700].indexOf(n) >= 0 ? n : 400;
  }

  function hexToRgb(hex) {
    var h = String(hex || '')
      .trim()
      .replace('#', '');
    if (h.length === 3) {
      h = h.charAt(0) + h.charAt(0) + h.charAt(1) + h.charAt(1) + h.charAt(2) + h.charAt(2);
    }
    if (!/^[0-9a-fA-F]{6}$/.test(h)) return [74, 158, 255];
    return [parseInt(h.slice(0, 2), 16), parseInt(h.slice(2, 4), 16), parseInt(h.slice(4, 6), 16)];
  }

  function rgbToHex(rgb) {
    return (
      '#' +
      rgb
        .map(function (v) {
          return Math.round(clamp(v, 0, 255)).toString(16).padStart(2, '0');
        })
        .join('')
    );
  }

  function rgbString(rgb) {
    return 'rgb(' + Math.round(rgb[0]) + ', ' + Math.round(rgb[1]) + ', ' + Math.round(rgb[2]) + ')';
  }

  function rgbaString(rgb, alpha) {
    return (
      'rgba(' +
      Math.round(rgb[0]) +
      ', ' +
      Math.round(rgb[1]) +
      ', ' +
      Math.round(rgb[2]) +
      ', ' +
      Math.round(clamp(alpha, 0, 1) * 1000) / 1000 +
      ')'
    );
  }

  /** amount < 0 变暗，amount > 0 变亮，范围 [-1, 1] */
  function shade(rgb, amount) {
    var target = amount < 0 ? 0 : 255;
    var t = Math.abs(amount);
    return rgb.map(function (v) {
      return v + (target - v) * t;
    });
  }

  function luminance(rgb) {
    var c = rgb.map(function (v) {
      v = v / 255;
      return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4);
    });
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  }

  function notifyError(message) {
    try {
      window.dispatchEvent(new CustomEvent('pcc-download-error', { detail: message }));
    } catch (e) {
      /* 忽略 */
    }
  }

  /* -------------------------------------------------------------------------
   * 默认配置与规范化
   * ----------------------------------------------------------------------- */
  function defaultConfig() {
    return {
      version: 1,
      // 默认关闭：加载原版深色界面，只有用户主动选择皮肤后才生效
      enabled: false,
      density: 'standard',
      liquidGlass: false,
      category: 'glass',
      preset: 'deep-space',
      mode: 'system',
      // color 是纯色背景 / 图片底色；customColor=false 时使用预设背景色
      background: { image: '', fill: 'cover', color: '', customColor: false },
      glass: { blur: 24, opacity: 0.58, tint: '#050912', tintOpacity: 0.24, border: 0.18 },
      solid: { base: '', customBase: false, opacity: 1, border: 0.12 },
      // 文字样式：空字符串表示跟随当前预设
      typography: {
        textColor: '',
        dimColor: '',
        fontFamily: '',
        fontSize: 14,
        fontWeight: 400
      },
      // 侧边栏 / 设置选项卡等小 UI 的样式
      navigation: {
        textColor: '',
        dimColor: '',
        activeColor: '',
        accentColor: '',
        itemBg: 0
      },
      icons: {
        avatar: '',
        primary: '',
        side1: '',
        side2: '',
        side3: '',
        side4: '',
        side5: '',
        side6: '',
        side7: '',
        side8: '',
        tab1: '',
        tab2: '',
        tab3: '',
        tab4: '',
        tab5: '',
        tab6: ''
      },
      templates: []
    };
  }

  function cloneConfig(c) {
    return {
      version: 1,
      enabled: !!c.enabled,
      density: c.density,
      liquidGlass: c.liquidGlass,
      category: c.category === 'solid' ? 'solid' : 'glass',
      preset: c.preset,
      mode: c.mode,
      background: Object.assign({}, c.background),
      glass: Object.assign({}, c.glass),
      solid: Object.assign({}, c.solid),
      typography: Object.assign({}, c.typography),
      navigation: Object.assign({}, c.navigation),
      icons: Object.assign({}, c.icons),
      templates: Array.isArray(c.templates) ? c.templates.slice() : []
    };
  }

  function normalizeConfig(raw) {
    var base = defaultConfig();
    var src = raw && typeof raw === 'object' ? raw : {};
    var cfg = {
      version: 1,
      enabled: !!src.enabled,
      density: src.density === 'compact' || src.density === 'comfortable' ? src.density : 'standard',
      liquidGlass: src.liquidGlass === true,
      category: src.category === 'solid' ? 'solid' : 'glass',
      preset: typeof src.preset === 'string' ? src.preset : '',
      mode: ['system', 'light', 'dark'].indexOf(src.mode) >= 0 ? src.mode : 'system',
      background: Object.assign({}, base.background, src.background || {}),
      glass: Object.assign({}, base.glass, src.glass || {}),
      solid: Object.assign({}, base.solid, src.solid || {}),
      typography: Object.assign({}, base.typography, src.typography || {}),
      navigation: Object.assign({}, base.navigation, src.navigation || {}),
      icons: Object.assign({}, base.icons, src.icons || {}),
      templates: Array.isArray(src.templates)
        ? src.templates.filter(function (t) {
            return t && typeof t === 'object' && typeof t.id === 'string';
          }).slice(0, MAX_TEMPLATES)
        : []
    };

    if (cfg.category === 'glass' && !Object.hasOwn(GLASS_PRESETS, cfg.preset)) cfg.preset = 'deep-space';
    if (cfg.category === 'solid' && !Object.hasOwn(SOLID_PRESETS, cfg.preset)) cfg.preset = 'deep-gray';

    cfg.background.image = typeof cfg.background.image === 'string' ? cfg.background.image : '';
    cfg.background.fill = ['cover', 'contain', 'stretch', 'tile'].indexOf(cfg.background.fill) >= 0
      ? cfg.background.fill
      : 'cover';
    cfg.background.color = validHexColor(cfg.background.color);
    cfg.background.customColor = !!cfg.background.customColor && !!cfg.background.color;

    cfg.typography.textColor = validHexColor(cfg.typography.textColor);
    cfg.typography.dimColor = validHexColor(cfg.typography.dimColor);
    cfg.typography.fontFamily = sanitizeFontFamily(cfg.typography.fontFamily);
    cfg.typography.fontSize = clamp(cfg.typography.fontSize, 12, 22);
    cfg.typography.fontWeight = validWeight(cfg.typography.fontWeight);

    cfg.navigation.textColor = validHexColor(cfg.navigation.textColor);
    cfg.navigation.dimColor = validHexColor(cfg.navigation.dimColor);
    cfg.navigation.activeColor = validHexColor(cfg.navigation.activeColor);
    cfg.navigation.accentColor = validHexColor(cfg.navigation.accentColor);
    cfg.navigation.itemBg = clamp(cfg.navigation.itemBg, 0, 0.6);

    cfg.glass.blur = clamp(cfg.glass.blur, 0, 40);
    cfg.glass.opacity = clamp(cfg.glass.opacity, 0.06, 1);
    cfg.glass.tint = /^#[0-9a-fA-F]{6}$/.test(cfg.glass.tint) ? cfg.glass.tint : '#0b1020';
    cfg.glass.tintOpacity = clamp(cfg.glass.tintOpacity, 0, 0.9);
    cfg.glass.border = clamp(cfg.glass.border, 0, 1);

    cfg.solid.customBase = !!cfg.solid.customBase;
    cfg.solid.base = typeof cfg.solid.base === 'string' ? cfg.solid.base : '';
    cfg.solid.opacity = clamp(cfg.solid.opacity, 0.3, 1);
    cfg.solid.border = clamp(cfg.solid.border, 0, 1);

    var cleanIcons = {};
    for (var i = 0; i < ICON_SLOTS.length; i++) {
      var slot = ICON_SLOTS[i];
      cleanIcons[slot] = typeof cfg.icons[slot] === 'string' ? cfg.icons[slot] : '';
    }
    cfg.icons = cleanIcons;
    return cfg;
  }

  /* -------------------------------------------------------------------------
   * 浏览器 / Tauri 环境
   * ----------------------------------------------------------------------- */
  function hasTauri() {
    return !!(window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function');
  }

  function invoke(cmd, args) {
    return window.__TAURI_INTERNALS__.invoke(cmd, args || {});
  }

  function waitForTauri(timeout) {
    return new Promise(function (resolve) {
      if (hasTauri()) return resolve(true);
      var start = Date.now();
      var timer = setInterval(function () {
        if (hasTauri()) {
          clearInterval(timer);
          resolve(true);
        } else if (Date.now() - start > (timeout || 1500)) {
          clearInterval(timer);
          resolve(false);
        }
      }, 40);
    });
  }

  function readLocal() {
    try {
      var raw = localStorage.getItem(STORAGE_KEY);
      return raw ? JSON.parse(raw) : null;
    } catch (e) {
      return null;
    }
  }

  function isGlassSupported() {
    try {
      return (
        typeof CSS !== 'undefined' &&
        (CSS.supports('backdrop-filter', 'blur(2px)') ||
          CSS.supports('-webkit-backdrop-filter', 'blur(2px)'))
      );
    } catch (e) {
      return false;
    }
  }

  /* -------------------------------------------------------------------------
   * 运行状态
   * ----------------------------------------------------------------------- */
  var config = normalizeConfig(defaultConfig());
  var glassSupported = isGlassSupported();
  var systemDark = true;
  try {
    systemDark = !!(window.matchMedia && window.matchMedia('(prefers-color-scheme: dark)').matches);
  } catch (e) {
    systemDark = true;
  }
  var saveTimer = null;
  var listeners = new Set();
  var resolveReady;
  var ready = new Promise(function (r) {
    resolveReady = r;
  });

  function resolveMode() {
    if (config.mode === 'light' || config.mode === 'dark') return config.mode;
    return systemDark ? 'dark' : 'light';
  }

  function getConfig() {
    return cloneConfig(config);
  }

  /* -------------------------------------------------------------------------
   * 配色计算
   * ----------------------------------------------------------------------- */
  var DEFAULT_FONT_FAMILY =
    '"Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", system-ui, sans-serif';

  /** 文字、导航、字号等用户自定义项，两套系列共用 */
  function styleOverrideVars(p, panelRgb, primary) {
    var textColor = config.typography.textColor || p.text;
    var dimColor = config.typography.dimColor || p.dim;
    var navActive = config.navigation.activeColor || primary;
    var navActiveRgb = hexToRgb(navActive);

    return {
      '--ui-text': textColor,
      '--ui-text-dim': dimColor,
      '--ui-nav-text': config.navigation.textColor || textColor,
      '--ui-nav-dim': config.navigation.dimColor || dimColor,
      '--ui-nav-active': navActive,
      '--ui-nav-active-soft': rgbaString(navActiveRgb, 0.16),
      '--ui-nav-active-border': rgbaString(navActiveRgb, 0.42),
      '--ui-nav-item-bg': rgbaString(panelRgb, clamp(config.navigation.itemBg, 0, 0.6)),
      '--ui-font-family': config.typography.fontFamily || DEFAULT_FONT_FAMILY,
      '--ui-font-size': clamp(config.typography.fontSize, 12, 22) + 'px',
      '--ui-font-weight': String(validWeight(config.typography.fontWeight))
    };
  }

  function glassPalette(mode) {
    var preset = GLASS_PRESETS[config.preset] || GLASS_PRESETS['deep-space'];
    var p = preset[mode];
    var fallback = !glassSupported;
    var opacity = clamp(config.glass.opacity, 0.06, 1);
    var borderAlpha = clamp(config.glass.border, 0, 1);
    var panelRgb = p.panelRgb;
    var deepRgb = shade(panelRgb, mode === 'light' ? -0.07 : -0.18);
    var hoverRgb = shade(panelRgb, mode === 'light' ? 0.03 : 0.08);
    var primary = config.navigation.accentColor || p.primary;
    var primaryRgb = hexToRgb(primary);
    var tintRgb = hexToRgb(config.glass.tint);
    var tintAlpha = clamp(config.glass.tintOpacity, 0, 0.9);

    var panel = fallback ? rgbString(panelRgb) : rgbaString(panelRgb, opacity);
    var panelHover = fallback
      ? rgbString(hoverRgb)
      : rgbaString(panelRgb, clamp(opacity + 0.12, 0, 1));
    var panelDeep = fallback
      ? rgbString(deepRgb)
      : rgbaString(deepRgb, clamp(opacity + 0.14, 0, 1));

    var borderRgb = p.borderRgb;
    var border = rgbaString(borderRgb, fallback ? Math.min(0.55, borderAlpha + 0.12) : borderAlpha);
    var borderSoft = rgbaString(borderRgb, Math.max(0.035, borderAlpha * 0.45));

    var heroA = fallback ? rgbString(shade(panelRgb, 0.04)) : rgbaString(panelRgb, clamp(opacity + 0.08, 0, 1));
    var heroB = fallback ? rgbString(shade(panelRgb, -0.02)) : rgbaString(panelRgb, opacity);
    var glow = rgbaString(primaryRgb, 0.15);
    var customBg = config.background.customColor ? validHexColor(config.background.color) : '';

    return Object.assign(
      {
        '--ui-base': customBg || p.base,
        '--ui-panel': panel,
        '--ui-panel-deep': panelDeep,
        '--ui-panel-hover': panelHover,
        '--ui-border-color': border,
        '--ui-border-soft': borderSoft,
        '--ui-primary': primary,
        '--ui-primary-dim': rgbToHex(shade(primaryRgb, -0.2)),
        '--ui-accent-soft': rgbaString(primaryRgb, 0.14),
        '--ui-accent-border': rgbaString(primaryRgb, 0.38),
        '--ui-hover': mode === 'light' ? 'rgba(15, 25, 40, 0.06)' : 'rgba(255, 255, 255, 0.07)',
        '--ui-tint': rgbaString(tintRgb, tintAlpha),
        '--ui-blur': clamp(config.glass.blur, 0, 40) + 'px',
        '--ui-hero':
          'radial-gradient(120% 130% at 100% 0%, ' +
          glow +
          ', transparent 55%), linear-gradient(180deg, ' +
          heroA +
          ' 0%, ' +
          heroB +
          ' 100%)'
      },
      styleOverrideVars(p, panelRgb, primary)
    );
  }

  function solidPalette(mode) {
    var preset = SOLID_PRESETS[config.preset] || SOLID_PRESETS['deep-gray'];
    var p = preset[mode];
    var custom = !!config.solid.customBase && /^#[0-9a-fA-F]{6}$/.test(config.solid.base || '');
    var panelRgb = custom ? hexToRgb(config.solid.base) : hexToRgb(p.panel);
    var lightPanel = luminance(panelRgb) > 0.55;
    var opacity = clamp(config.solid.opacity, 0.3, 1);
    var borderAlpha = clamp(config.solid.border, 0, 1);

    var text = custom ? (lightPanel ? '#141821' : '#eef1f7') : p.text;
    var dim = custom ? (lightPanel ? '#57616f' : '#a0a8b8') : p.dim;
    var primary = config.navigation.accentColor || p.primary;
    var primaryRgb = hexToRgb(primary);

    var deepRgb = shade(panelRgb, lightPanel ? -0.05 : -0.2);
    var hoverRgb = shade(panelRgb, lightPanel ? 0.03 : 0.08);
    var baseColor = custom
      ? rgbToHex(shade(panelRgb, lightPanel ? -0.06 : -0.35))
      : p.base;

    var panel = opacity >= 0.999 ? rgbString(panelRgb) : rgbaString(panelRgb, opacity);
    var panelDeep = opacity >= 0.999 ? rgbString(deepRgb) : rgbaString(deepRgb, clamp(opacity + 0.15, 0, 1));
    var panelHover = opacity >= 0.999 ? rgbString(hoverRgb) : rgbaString(hoverRgb, clamp(opacity + 0.08, 0, 1));

    var borderRgb = lightPanel ? [15, 25, 40] : [255, 255, 255];
    var border = rgbaString(borderRgb, borderAlpha);
    var borderSoft = rgbaString(borderRgb, Math.max(0.035, borderAlpha * 0.5));

    var heroA = rgbString(shade(panelRgb, lightPanel ? 0.02 : 0.05));
    var heroB = rgbString(shade(panelRgb, lightPanel ? -0.015 : -0.02));
    var glow = rgbaString(primaryRgb, 0.14);
    var customBg = config.background.customColor ? validHexColor(config.background.color) : '';

    // 自定义底色时自动选择深色/浅色文字，再叠加用户手动指定的文字颜色
    var effective = Object.assign({}, p, { text: text, dim: dim });

    return Object.assign(
      {
        '--ui-base': customBg || baseColor,
        '--ui-panel': panel,
        '--ui-panel-deep': panelDeep,
        '--ui-panel-hover': panelHover,
        '--ui-border-color': border,
        '--ui-border-soft': borderSoft,
        '--ui-primary': primary,
        '--ui-primary-dim': rgbToHex(shade(primaryRgb, -0.2)),
        '--ui-accent-soft': rgbaString(primaryRgb, 0.15),
        '--ui-accent-border': rgbaString(primaryRgb, 0.4),
        '--ui-hover': lightPanel ? 'rgba(15, 25, 40, 0.07)' : 'rgba(255, 255, 255, 0.08)',
        '--ui-tint': 'transparent',
        '--ui-blur': '0px',
        '--ui-hero':
          'radial-gradient(120% 130% at 100% 0%, ' +
          glow +
          ', transparent 55%), linear-gradient(180deg, ' +
          heroA +
          ' 0%, ' +
          heroB +
          ' 100%)'
      },
      styleOverrideVars(effective, panelRgb, primary)
    );
  }

  function buildPalette() {
    return config.category === 'solid' ? solidPalette(resolveMode()) : glassPalette(resolveMode());
  }

  /* -------------------------------------------------------------------------
   * 应用 / 清除视觉效果
   * ----------------------------------------------------------------------- */
  function clearVisual() {
    var root = document.documentElement;
    [
      'data-ui-enabled',
      'data-ui-category',
      'data-ui-mode',
      'data-ui-fill',
      'data-ui-fallback',
      'data-ui-has-image',
      'data-ui-icon-slots'
    ].forEach(function (name) {
      root.removeAttribute(name);
    });
    for (var i = root.style.length - 1; i >= 0; i--) {
      var prop = root.style[i];
      if (prop && prop.indexOf('--ui-') === 0) root.style.removeProperty(prop);
    }
  }

  // 这两项属于设备偏好。关闭自定义配色和切换模板均不影响它们。
  function applyPreferences() {
    var root = document.documentElement;
    if (root.dataset.density !== config.density) root.dataset.density = config.density;
    var liquid = String(config.liquidGlass);
    if (root.dataset.liquidGlass !== liquid) root.dataset.liquidGlass = liquid;
  }

  function applyVisual() {
    var root = document.documentElement;
    applyPreferences();
    if (!config.enabled) {
      clearVisual();
      if (config.mode !== 'system') root.setAttribute('data-ui-mode', config.mode);
      return;
    }

    var mode = resolveMode();
    root.setAttribute('data-ui-enabled', 'true');
    root.setAttribute('data-ui-category', config.category);
    root.setAttribute('data-ui-mode', mode);
    root.setAttribute('data-ui-fill', config.background.fill);
    root.toggleAttribute('data-ui-has-image', Boolean(config.background.image));

    if (config.category === 'glass' && !glassSupported) {
      root.setAttribute('data-ui-fallback', 'solid');
    } else {
      root.removeAttribute('data-ui-fallback');
    }

    var activeSlots = ICON_SLOTS.filter(function (slot) {
      return !!config.icons[slot];
    });
    if (activeSlots.length) root.setAttribute('data-ui-icon-slots', activeSlots.join(' '));
    else root.removeAttribute('data-ui-icon-slots');

    var vars = buildPalette();
    Object.keys(vars).forEach(function (name) {
      root.style.setProperty(name, vars[name]);
    });

    root.style.setProperty(
      '--ui-bg-image',
      config.background.image ? 'url("' + config.background.image + '")' : 'none'
    );

    ICON_SLOTS.forEach(function (slot) {
      var value = config.icons[slot];
      if (value) root.style.setProperty('--ui-icon-' + slot, 'url("' + value + '")');
      else root.style.removeProperty('--ui-icon-' + slot);
    });
  }

  /* -------------------------------------------------------------------------
   * 通知 / 持久化
   * ----------------------------------------------------------------------- */
  function notify() {
    var snapshot = getConfig();
    listeners.forEach(function (fn) {
      try {
        fn(snapshot);
      } catch (e) {
        /* 单个监听器失败不影响其他监听器 */
      }
    });
  }

  function scheduleSave() {
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(function () {
      saveTimer = null;
      persist().catch(function () { window.dispatchEvent(new Event('theme-save-error', { cancelable: true })); });
    }, 400);
  }

  async function persist() {
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    var snapshot = getConfig();
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(snapshot));
    } catch (e) {
      // localStorage 容量不足时忽略，Tauri 端仍会写入 JSON 文件
    }
    if (hasTauri()) {
      var result = await invoke('save_ui_theme', { theme: snapshot });
      if (!result || result.code !== 200) throw new Error(result && result.msg || '外观保存失败');
    }
    window.dispatchEvent(new Event('theme-saved'));
  }

  async function loadConfig() {
    var loaded = null;
    if (hasTauri()) {
      try {
        var r = await invoke('load_ui_theme');
        if (r && r.code === 200 && r.data) loaded = r.data;
      } catch (e) {
        /* 忽略，稍后使用本地缓存 */
      }
    }
    if (!loaded) {
      var local = readLocal();
      if (local) loaded = local;
    }
    config = normalizeConfig(loaded || defaultConfig());
  }

  /* -------------------------------------------------------------------------
   * 对外操作
   * ----------------------------------------------------------------------- */
  function apply(next, options) {
    var opts = options || {};
    config = normalizeConfig(next);
    applyVisual();
    if (opts.save !== false) scheduleSave();
    notify();
    return getConfig();
  }

  function presetMeta(category) {
    var source = category === 'solid' ? SOLID_PRESETS : GLASS_PRESETS;
    return Object.keys(source).map(function (id) {
      var p = source[id];
      return {
        id: id,
        name: p.name,
        featured: p.featured === true,
        light: {
          base: p.light.base,
          panel: p.light.panelRgb ? rgbToHex(p.light.panelRgb) : p.light.panel,
          text: p.light.text,
          dim: p.light.dim,
          primary: p.light.primary
        },
        dark: {
          base: p.dark.base,
          panel: p.dark.panelRgb ? rgbToHex(p.dark.panelRgb) : p.dark.panel,
          text: p.dark.text,
          dim: p.dark.dim,
          primary: p.dark.primary
        }
      };
    });
  }

  function getPresets() {
    return { glass: presetMeta('glass'), solid: presetMeta('solid') };
  }

  function setCategory(category) {
    var next = cloneConfig(config);
    next.enabled = true;
    next.category = category === 'solid' ? 'solid' : 'glass';
    if (next.category === 'glass') {
      next.preset = 'deep-space';
      Object.assign(next.glass, GLASS_PRESETS['deep-space'].defaults);
    } else {
      next.preset = 'deep-gray';
      next.solid.customBase = false;
      next.solid.base = '';
      next.solid.opacity = 1;
      next.solid.border = 0.12;
    }
    return apply(next);
  }

  function applyPreset(category, id) {
    var cat = category === 'solid' ? 'solid' : 'glass';
    var source = cat === 'solid' ? SOLID_PRESETS : GLASS_PRESETS;
    if (!Object.hasOwn(source, id)) return getConfig();
    var preset = source[id];

    var next = cloneConfig(config);
    next.enabled = true;
    next.category = cat;
    next.preset = id;
    if (preset.featured) {
      // 清除单色覆盖，浅色和深色才能各自跟随模板。
      next.background.customColor = false;
      next.typography.textColor = next.typography.dimColor = '';
      next.navigation.textColor = next.navigation.dimColor = '';
      next.navigation.activeColor = next.navigation.accentColor = '';
    }
    if (cat === 'glass') {
      Object.assign(next.glass, preset.defaults);
    } else {
      next.solid.customBase = false;
      next.solid.base = '';
      next.solid.opacity = 1;
      next.solid.border = 0.12;
    }
    return apply(next);
  }

  function setPreferences(patch) {
    // 切换间距和渲染方式时不重写整套颜色、图标和大体积背景图。
    if (['compact', 'standard', 'comfortable'].indexOf(patch.density) >= 0) {
      config.density = patch.density;
    }
    if (typeof patch.liquidGlass === 'boolean') config.liquidGlass = patch.liquidGlass;
    applyPreferences();
    scheduleSave();
    notify();
    return getConfig();
  }

  function setMode(mode) {
    var next = cloneConfig(config);
    next.mode = ['system', 'light', 'dark'].indexOf(mode) >= 0 ? mode : 'system';
    return apply(next);
  }

  function setBackground(image, fill) {
    var next = cloneConfig(config);
    next.background.image = typeof image === 'string' ? image : '';
    if (fill) next.background.fill = fill;
    next.enabled = true;
    return apply(next);
  }

  function setFill(fill) {
    var next = cloneConfig(config);
    if (['cover', 'contain', 'stretch', 'tile'].indexOf(fill) >= 0) next.background.fill = fill;
    return apply(next);
  }

  function setBackgroundColor(color) {
    var next = cloneConfig(config);
    var value = validHexColor(color);
    if (!value) return getConfig();
    next.background.color = value;
    next.background.customColor = true;
    next.enabled = true;
    return apply(next);
  }

  function resetBackgroundColor() {
    var next = cloneConfig(config);
    next.background.color = '';
    next.background.customColor = false;
    return apply(next);
  }

  function updateTypography(patch) {
    var next = cloneConfig(config);
    Object.keys(patch || {}).forEach(function (key) {
      next.typography[key] = patch[key];
    });
    next.enabled = true;
    return apply(next);
  }

  function updateNavigation(patch) {
    var next = cloneConfig(config);
    Object.keys(patch || {}).forEach(function (key) {
      next.navigation[key] = patch[key];
    });
    next.enabled = true;
    return apply(next);
  }

  function setIcon(slot, dataUrl) {
    if (ICON_SLOTS.indexOf(slot) < 0) return getConfig();
    var next = cloneConfig(config);
    next.icons[slot] = typeof dataUrl === 'string' ? dataUrl : '';
    next.enabled = true;
    return apply(next);
  }

  function resetIcon(slot) {
    return setIcon(slot, '');
  }

  function disable() {
    var next = cloneConfig(config);
    next.enabled = false;
    return apply(next);
  }

  async function reset() {
    config = normalizeConfig(defaultConfig());
    applyVisual();
    notify();
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
    }
    try {
      localStorage.removeItem(STORAGE_KEY);
    } catch (e) {
      /* 忽略 */
    }
    if (hasTauri()) {
      try {
        await invoke('reset_ui_theme');
      } catch (e) {
        /* 忽略 */
      }
    }
    return getConfig();
  }

  async function reload() {
    await waitForTauri();
    await loadConfig();
    applyVisual();
    await autoFixTextContrast();
    notify();
    return getConfig();
  }

  async function saveNow() {
    await persist();
    return getConfig();
  }

  function snapshot() {
    var c = cloneConfig(config);
    return {
      version: 1,
      enabled: c.enabled,
      category: c.category,
      preset: c.preset,
      mode: c.mode,
      background: Object.assign({}, c.background),
      glass: Object.assign({}, c.glass),
      solid: Object.assign({}, c.solid),
      typography: Object.assign({}, c.typography),
      navigation: Object.assign({}, c.navigation),
      icons: Object.assign({}, c.icons)
    };
  }

  function saveTemplate(name) {
    if (config.templates.length >= MAX_TEMPLATES) return null;
    var entry = {
      id: 'tpl-' + Date.now().toString(36) + '-' + Math.random().toString(36).slice(2, 7),
      name: String(name || '').trim() || '未命名模板',
      createdAt: new Date().toLocaleString(),
      data: snapshot()
    };
    var next = cloneConfig(config);
    next.templates = [entry].concat(next.templates);
    config = normalizeConfig(next);
    applyVisual();
    scheduleSave();
    notify();
    return entry;
  }

  function applyTemplate(id) {
    var found = config.templates.find(function (t) {
      return t.id === id;
    });
    if (!found || !found.data) return getConfig();
    var next = normalizeConfig(found.data);
    next.enabled = found.data.enabled !== false;
    next.density = config.density;
    next.liquidGlass = config.liquidGlass;
    next.templates = config.templates.slice();
    return apply(next);
  }

  function deleteTemplate(id) {
    var next = cloneConfig(config);
    next.templates = next.templates.filter(function (t) {
      return t.id !== id;
    });
    config = normalizeConfig(next);
    scheduleSave();
    notify();
    return getConfig();
  }

  function getTemplates() {
    return config.templates.map(function (t) {
      return { id: t.id, name: t.name, createdAt: t.createdAt };
    });
  }

  /* -------------------------------------------------------------------------
   * 图片读取：仅在用户主动选择文件后调用
   * ----------------------------------------------------------------------- */
  /**
   * 计算已导入背景图片的平均亮度。
   * 只在内存中处理 data URL，不会访问磁盘。
   */
  function imageLuminance(src) {
    return new Promise(function (resolve) {
      if (!src) return resolve(0.5);
      var img = new Image();
      img.onload = function () {
        try {
          var canvas = document.createElement('canvas');
          canvas.width = 32;
          canvas.height = 32;
          var ctx = canvas.getContext('2d');
          if (!ctx) return resolve(0.5);
          ctx.drawImage(img, 0, 0, 32, 32);
          var data = ctx.getImageData(0, 0, 32, 32).data;
          var sum = 0;
          var count = 0;
          for (var i = 0; i < data.length; i += 4) {
            if (data[i + 3] < 24) continue;
            sum += (0.2126 * data[i] + 0.7152 * data[i + 1] + 0.0722 * data[i + 2]) / 255;
            count++;
          }
          resolve(count ? sum / count : 0.5);
        } catch (e) {
          resolve(0.5);
        }
      };
      img.onerror = function () {
        resolve(0.5);
      };
      img.src = src;
    });
  }

  /**
   * 旧配置升级：有背景图但从未设置文字颜色时，
   * 按图片平均亮度自动选择深色/浅色文字，避免导航和选项卡看不清。
   */
  async function autoFixTextContrast() {
    if (!config.enabled || config.category === 'solid' || !config.background.image) return false;
    if (
      config.typography.textColor ||
      config.typography.dimColor ||
      config.navigation.textColor ||
      config.navigation.dimColor
    ) {
      return false;
    }
    var luma = await imageLuminance(config.background.image);
    var dark = luma > 0.55;
    config.typography.textColor = dark ? '#1b2331' : '#eef2fb';
    config.typography.dimColor = dark ? '#59657a' : '#aab4ca';
    config.navigation.textColor = '';
    config.navigation.dimColor = '';
    config.navigation.activeColor = '';
    applyVisual();
    scheduleSave();
    notify();
    return true;
  }

  function readImage(file, options) {
    var opts = options || {};
    var maxSize = opts.maxSize || 1920;
    var mime = opts.mime || 'image/jpeg';
    var quality = typeof opts.quality === 'number' ? opts.quality : 0.86;
    var limit = opts.limitBytes || MAX_BG_BYTES;

    return new Promise(function (resolve, reject) {
      if (!file || typeof file.size !== 'number') {
        reject(new Error('没有选择图片文件'));
        return;
      }
      if (file.type && file.type.indexOf('image/') !== 0) {
        reject(new Error('请选择图片文件'));
        return;
      }
      if (file.size > limit) {
        reject(new Error('图片不能超过 ' + Math.round(limit / 1024 / 1024) + ' MB'));
        return;
      }

      var objectUrl = URL.createObjectURL(file);
      var img = new Image();
      img.onload = function () {
        try {
          var scale = Math.min(1, maxSize / Math.max(img.width, img.height));
          var width = Math.max(1, Math.round(img.width * scale));
          var height = Math.max(1, Math.round(img.height * scale));
          var canvas = document.createElement('canvas');
          canvas.width = width;
          canvas.height = height;
          var ctx = canvas.getContext('2d');
          if (!ctx) throw new Error('当前环境无法处理图片');
          if (mime === 'image/jpeg') {
            // JPEG 不支持透明通道，先铺白底避免透明区域变黑
            ctx.fillStyle = '#ffffff';
            ctx.fillRect(0, 0, width, height);
          }
          ctx.drawImage(img, 0, 0, width, height);
          resolve(canvas.toDataURL(mime, quality));
        } catch (e) {
          reject(e instanceof Error ? e : new Error('图片处理失败'));
        } finally {
          URL.revokeObjectURL(objectUrl);
        }
      };
      img.onerror = function () {
        URL.revokeObjectURL(objectUrl);
        reject(new Error('图片解码失败，请换一张图片'));
      };
      img.src = objectUrl;
    });
  }

  /* -------------------------------------------------------------------------
   * 系统主题变化
   * ----------------------------------------------------------------------- */
  try {
    var mq = window.matchMedia('(prefers-color-scheme: dark)');
    var onSystemThemeChange = function (event) {
      systemDark = !!event.matches;
      if (config.mode === 'system') {
        if (config.enabled) applyVisual();
        notify();
      }
    };
    if (mq.addEventListener) mq.addEventListener('change', onSystemThemeChange);
    else if (mq.addListener) mq.addListener(onSystemThemeChange);
  } catch (e) {
    /* 不支持时保持默认 */
  }

  /* -------------------------------------------------------------------------
   * 对外 API
   * ----------------------------------------------------------------------- */
  var api = {
    version: '1.0.0',
    ready: ready,
    maxImageBytes: { background: MAX_BG_BYTES, icon: MAX_ICON_BYTES },
    getConfig: getConfig,
    getPresets: getPresets,
    getTemplates: getTemplates,
    maxTemplates: MAX_TEMPLATES,
    getResolvedMode: resolveMode,
    isGlassSupported: function () {
      return glassSupported;
    },
    subscribe: function (fn) {
      if (typeof fn !== 'function') return function () {};
      listeners.add(fn);
      return function () {
        listeners.delete(fn);
      };
    },
    apply: apply,
    setCategory: setCategory,
    setPreferences: setPreferences,
    applyPreset: applyPreset,
    setMode: setMode,
    setBackground: setBackground,
    setFill: setFill,
    setBackgroundColor: setBackgroundColor,
    resetBackgroundColor: resetBackgroundColor,
    updateTypography: updateTypography,
    updateNavigation: updateNavigation,
    setIcon: setIcon,
    resetIcon: resetIcon,
    disable: disable,
    reset: reset,
    reload: reload,
    saveNow: saveNow,
    saveTemplate: saveTemplate,
    applyTemplate: applyTemplate,
    deleteTemplate: deleteTemplate,
    readImage: readImage
  };

  window.XiaomingTheme = api;

  /* -------------------------------------------------------------------------
   * 启动：先用本地缓存立即恢复，再从 Tauri 数据目录读取权威配置
   * ----------------------------------------------------------------------- */
  async function init() {
    applyPreferences();
    var cached = readLocal();
    if (cached) {
      try {
        config = normalizeConfig(cached);
        applyVisual();
      } catch (e) {
        /* 缓存损坏时使用默认配置 */
      }
    }
    await waitForTauri();
    await loadConfig();
    applyVisual();
    await autoFixTextContrast();
    notify();
    resolveReady(api);
  }

  init();
})();
