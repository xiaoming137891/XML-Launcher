import type { MaterialEntry } from './types';

/** 常用原版方块的中文名；未收录的 Mod 方块保留原始命名空间 ID。 */
const BLOCKS: Record<string, string> = {
  air: '空气',
  stone: '石头',
  granite: '花岗岩',
  polished_granite: '磨制花岗岩',
  diorite: '闪长岩',
  polished_diorite: '磨制闪长岩',
  andesite: '安山岩',
  polished_andesite: '磨制安山岩',
  deepslate: '深板岩',
  cobbled_deepslate: '深板岩圆石',
  polished_deepslate: '磨制深板岩',
  deepslate_bricks: '深板岩砖',
  deepslate_tiles: '深板岩瓦',
  tuff: '凝灰岩',
  calcite: '方解石',
  dirt: '泥土',
  coarse_dirt: '砂土',
  rooted_dirt: '缠根泥土',
  grass_block: '草方块',
  podzol: '灰化土',
  mycelium: '菌丝体',
  farmland: '耕地',
  mud: '泥巴',
  clay: '黏土',
  gravel: '沙砾',
  sand: '沙子',
  red_sand: '红沙',
  sandstone: '砂岩',
  red_sandstone: '红砂岩',
  snow: '雪',
  snow_block: '雪块',
  ice: '冰',
  packed_ice: '浮冰',
  blue_ice: '蓝冰',
  water: '水',
  lava: '岩浆',
  bedrock: '基岩',
  obsidian: '黑曜石',
  crying_obsidian: '哭泣的黑曜石',
  netherrack: '下界岩',
  soul_sand: '灵魂沙',
  soul_soil: '灵魂土',
  glowstone: '萤石',
  magma_block: '岩浆块',
  end_stone: '末地石',
  end_stone_bricks: '末地石砖',
  purpur_block: '紫珀块',
  purpur_pillar: '紫珀柱',
  prismarine: '海晶石',
  dark_prismarine: '暗海晶石',
  sea_lantern: '海晶灯',
  sponge: '海绵',
  wet_sponge: '湿海绵',
  glass: '玻璃',
  tinted_glass: '遮光玻璃',
  terracotta: '陶瓦',
  bricks: '砖块',
  stone_bricks: '石砖',
  mossy_stone_bricks: '苔石砖',
  cracked_stone_bricks: '裂纹石砖',
  chiseled_stone_bricks: '錾制石砖',
  nether_bricks: '下界砖',
  red_nether_bricks: '红色下界砖',
  quartz_block: '石英块',
  smooth_quartz: '平滑石英块',
  coal_ore: '煤矿石',
  iron_ore: '铁矿石',
  copper_ore: '铜矿石',
  gold_ore: '金矿石',
  redstone_ore: '红石矿石',
  lapis_ore: '青金石矿石',
  diamond_ore: '钻石矿石',
  emerald_ore: '绿宝石矿石',
  deepslate_coal_ore: '深层煤矿石',
  deepslate_iron_ore: '深层铁矿石',
  deepslate_copper_ore: '深层铜矿石',
  deepslate_gold_ore: '深层金矿石',
  deepslate_redstone_ore: '深层红石矿石',
  deepslate_lapis_ore: '深层青金石矿石',
  deepslate_diamond_ore: '深层钻石矿石',
  deepslate_emerald_ore: '深层绿宝石矿石',
  coal_block: '煤炭块',
  iron_block: '铁块',
  copper_block: '铜块',
  gold_block: '金块',
  redstone_block: '红石块',
  lapis_block: '青金石块',
  diamond_block: '钻石块',
  emerald_block: '绿宝石块',
  netherite_block: '下界合金块',
  amethyst_block: '紫水晶块',
  crafting_table: '工作台',
  furnace: '熔炉',
  blast_furnace: '高炉',
  smoker: '烟熏炉',
  chest: '箱子',
  trapped_chest: '陷阱箱',
  barrel: '木桶',
  bookshelf: '书架',
  lectern: '讲台',
  anvil: '铁砧',
  enchanting_table: '附魔台',
  beacon: '信标',
  torch: '火把',
  soul_torch: '灵魂火把',
  lantern: '灯笼',
  soul_lantern: '灵魂灯笼',
  ladder: '梯子',
  scaffolding: '脚手架',
  rail: '铁轨',
  powered_rail: '动力铁轨',
  detector_rail: '探测铁轨',
  activator_rail: '激活铁轨',
  tnt: 'TNT',
  target: '标靶',
  note_block: '音符盒',
  jukebox: '唱片机',
  dispenser: '发射器',
  dropper: '投掷器',
  hopper: '漏斗',
  observer: '侦测器',
  piston: '活塞',
  sticky_piston: '粘性活塞',
  piston_head: '活塞头',
  slime_block: '黏液块',
  honey_block: '蜂蜜块',
  cobweb: '蜘蛛网',
  hay_block: '干草捆',
  melon: '西瓜',
  pumpkin: '南瓜',
  carved_pumpkin: '雕刻南瓜',
  jack_o_lantern: '南瓜灯',
  cactus: '仙人掌',
  bamboo: '竹子',
  sugar_cane: '甘蔗',
  kelp: '海带',
  seagrass: '海草',
  short_grass: '矮草',
  tall_grass: '高草',
  fern: '蕨',
  large_fern: '大型蕨',
  dead_bush: '枯萎的灌木',
  vine: '藤蔓',
  lily_pad: '睡莲',
  dandelion: '蒲公英',
  poppy: '虞美人',
  blue_orchid: '兰花',
  allium: '绒球葱',
  azure_bluet: '蓝花美耳草',
  red_tulip: '红色郁金香',
  orange_tulip: '橙色郁金香',
  white_tulip: '白色郁金香',
  pink_tulip: '粉色郁金香',
  oxeye_daisy: '滨菊',
  cornflower: '矢车菊',
  lily_of_the_valley: '铃兰',
  sunflower: '向日葵',
  lilac: '丁香',
  rose_bush: '玫瑰丛',
  peony: '牡丹',
  brown_mushroom: '棕色蘑菇',
  red_mushroom: '红色蘑菇',
  brown_mushroom_block: '棕色蘑菇方块',
  red_mushroom_block: '红色蘑菇方块',
  mushroom_stem: '蘑菇柄',
  wheat: '小麦',
  carrots: '胡萝卜',
  potatoes: '马铃薯',
  beetroots: '甜菜根',
  pumpkin_stem: '南瓜茎',
  melon_stem: '西瓜茎',
  oak_sapling: '橡树树苗',
  spruce_sapling: '云杉树苗',
  birch_sapling: '白桦树苗',
  jungle_sapling: '丛林树苗',
  acacia_sapling: '金合欢树苗',
  dark_oak_sapling: '深色橡木树苗',
  cherry_sapling: '樱花树苗',
  mangrove_propagule: '红树胎生苗',
  azalea: '杜鹃花丛',
  flowering_azalea: '盛开的杜鹃花丛',
  big_dripleaf: '大型垂滴叶',
  small_dripleaf: '小型垂滴叶',
  glow_lichen: '发光地衣',
  moss_block: '苔藓块',
  moss_carpet: '苔藓地毯',
  sculk: '幽匿块',
  sculk_catalyst: '幽匿催发体',
  sculk_sensor: '幽匿感测体',
  sculk_shrieker: '幽匿尖啸体',
  sculk_vein: '幽匿脉络',
  amethyst_cluster: '紫水晶簇',
  budding_amethyst: '紫水晶母岩',
  pointed_dripstone: '滴水石锥',
  dripstone_block: '滴水石块',
  mud_bricks: '泥砖',
  packed_mud: '泥坯',
  reinforced_deepslate: '强化深板岩'
};

const COLORS: Record<string, string> = {
  white: '白色',
  orange: '橙色',
  magenta: '品红色',
  light_blue: '淡蓝色',
  yellow: '黄色',
  lime: '黄绿色',
  pink: '粉红色',
  gray: '灰色',
  light_gray: '淡灰色',
  cyan: '青色',
  purple: '紫色',
  blue: '蓝色',
  brown: '棕色',
  green: '绿色',
  red: '红色',
  black: '黑色'
};

const WOODS: Record<string, string> = {
  oak: '橡木',
  spruce: '云杉',
  birch: '白桦',
  jungle: '丛林',
  acacia: '金合欢',
  dark_oak: '深色橡木',
  mangrove: '红树',
  cherry: '樱花',
  bamboo: '竹',
  crimson: '绯红',
  warped: '诡异'
};

const WOOD_SUFFIXES: Array<[string, string]> = [
  ['_planks', '木板'],
  ['_stairs', '楼梯'],
  ['_slab', '台阶'],
  ['_door', '门'],
  ['_trapdoor', '活板门'],
  ['_fence_gate', '栅栏门'],
  ['_fence', '栅栏'],
  ['_sign', '告示牌'],
  ['_hanging_sign', '悬挂告示牌'],
  ['_button', '按钮'],
  ['_pressure_plate', '压力板'],
  ['_leaves', '树叶'],
  ['_sapling', '树苗'],
  ['_log', '原木'],
  ['_wood', '木头']
];

const COLOR_SUFFIXES: Array<[string, string]> = [
  ['_wool', '羊毛'],
  ['_concrete', '混凝土'],
  ['_concrete_powder', '混凝土粉末'],
  ['_terracotta', '陶瓦'],
  ['_glazed_terracotta', '带釉陶瓦'],
  ['_stained_glass', '染色玻璃'],
  ['_stained_glass_pane', '染色玻璃板'],
  ['_carpet', '地毯'],
  ['_bed', '床'],
  ['_banner', '旗帜'],
  ['_shulker_box', '潜影盒'],
  ['_candle', '蜡烛']
];

const STATE_KEYS: Record<string, string> = {
  facing: '朝向',
  half: '半区',
  type: '类型',
  shape: '形状',
  axis: '轴',
  open: '开启',
  hinge: '铰链',
  powered: '通电',
  lit: '点亮',
  waterlogged: '含水',
  rotation: '旋转',
  age: '生长',
  layers: '层数',
  distance: '距离',
  persistent: '持续',
  snowy: '积雪',
  conditional: '条件',
  level: '液面等级',
  power: '充能',
  bites: '咬合',
  eggs: '蛋数',
  hatch: '孵化',
  pickles: '数量',
  moisture: '湿度',
  note: '音高',
  instrument: '乐器',
  in_wall: '在墙内',
  attached: '附着',
  disarmed: '已拆除',
  has_record: '有唱片',
  locked: '锁定',
  delay: '延迟',
  north: '北',
  south: '南',
  east: '东',
  west: '西',
  up: '上',
  down: '下',
  top: '上半',
  bottom: '下半',
  upper: '上半',
  lower: '下半',
  left: '左',
  right: '右',
  double: '双层',
  straight: '直',
  inner_left: '内左',
  inner_right: '内右',
  outer_left: '外左',
  outer_right: '外右',
  single: '单个',
  none: '无',
  true: '是',
  false: '否',
  x: 'X 轴',
  y: 'Y 轴',
  z: 'Z 轴'
};

function translateStateValue(value: string): string {
  const direct = STATE_KEYS[value];
  if (direct) return direct;
  return value;
}

export function blockDisplayName(stateId: string): string {
  const base = stateId.split('[')[0].trim();
  const path = base.includes(':') ? base.slice(base.indexOf(':') + 1) : base;
  if (BLOCKS[path]) return BLOCKS[path];

  for (const [suffix, label] of COLOR_SUFFIXES) {
    if (path.endsWith(suffix)) {
      const prefix = path.slice(0, -suffix.length);
      if (COLORS[prefix]) return `${COLORS[prefix]}${label}`;
    }
  }

  let woodPath = path;
  let woodPrefix = '';
  if (woodPath.startsWith('stripped_')) {
    woodPrefix = '去皮';
    woodPath = woodPath.slice('stripped_'.length);
  }
  for (const [wood, woodName] of Object.entries(WOODS)) {
    if (!woodPath.startsWith(`${wood}_`)) continue;
    const rest = woodPath.slice(wood.length + 1);
    for (const [suffix, label] of WOOD_SUFFIXES) {
      if (rest === suffix.slice(1)) return `${woodPrefix}${woodName}${label}`;
    }
  }

  if (path.endsWith('_stairs')) return `${path.slice(0, -7).replace(/_/g, ' ')} 楼梯`;
  if (path.endsWith('_slab')) return `${path.slice(0, -5).replace(/_/g, ' ')} 台阶`;
  if (path.endsWith('_door')) return `${path.slice(0, -5).replace(/_/g, ' ')} 门`;
  if (path.endsWith('_trapdoor')) return `${path.slice(0, -9).replace(/_/g, ' ')} 活板门`;
  return base;
}

export function stateDisplay(stateId: string): string {
  const start = stateId.indexOf('[');
  if (start < 0) return '';
  const raw = stateId.slice(start + 1).replace(/\]$/, '');
  return raw
    .split(',')
    .map((part) => {
      const [key, value] = part.split('=');
      if (!key || value === undefined) return part;
      return `${STATE_KEYS[key] || key}=${translateStateValue(value)}`;
    })
    .join('，');
}

/**
 * 复制 / 导出使用的文本，严格保持 Litematica 原版格式。
 * 中文名称只用于界面显示，不进入此文本。
 */
export function materialText(materials: MaterialEntry[]): string {
  const sorted = [...materials].sort(
    (a, b) => b.count - a.count || a.id.localeCompare(b.id)
  );
  return ['Materials:', ...sorted.map((item) => `${item.id}: ${item.count}`)].join('\n') + '\n';
}
