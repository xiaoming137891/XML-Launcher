import { createRoot } from 'react-dom/client';
import { useLayoutEffect, useRef, type ReactNode } from 'react';
import { GlassButton, GlassButtonGroup, GlassButtonGroupItem } from '@/components/liquid-glass';
import { GlassTabBar, GlassTabBarPanel } from '@/components/liquid-glass/glass-tab-bar';
import {
  GlassDialog, GlassDialogClose, GlassDialogContent, GlassDialogDescription,
  GlassDialogFooter, GlassDialogTitle
} from '@/components/liquid-glass/glass-dialog';
import { paths, resolveIcon } from '$lib/pcl-icons';
import './glass.css';

export type GlassMount<P> = { update(next: P): void; destroy(): void };
export type NavProps = {
  items: readonly { href: string; title: string; icon: string; slot?: string }[];
  value: string;
  onChange(href: string): void;
};
export type ToolsProps = {
  label: string;
  items: readonly { id: string; label: string; icon: string; slot?: string; disabled?: boolean; title?: string; danger?: boolean }[];
  size?: 'sm' | 'md';
  iconsOnly?: boolean;
  onAction(id: string): void;
};
export type ActionProps = {
  label: string;
  icon?: string;
  slot?: string;
  disabled?: boolean;
  onclick(): void;
};
export type ConfirmProps = {
  open: boolean;
  title: string;
  description?: string;
  confirmLabel: string;
  cancelLabel?: string;
  disabled?: boolean;
  onConfirm(): void;
  onCancel(): void;
};

function Icon({ name, size }: { name: string; size: number }) {
  const icon = resolveIcon(name);
  if (!icon && name === 'add') return (
    <svg aria-hidden="true" width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor"
      strokeWidth={1.8} strokeLinecap="round"><path d="M3 12h18M12 3v18" /></svg>
  );
  const shape = icon ?? paths.more;
  return (
    <svg aria-hidden="true" viewBox={shape.box} width={size} height={size}
      fill="currentColor" fillRule={shape.nonzero ? 'nonzero' : 'evenodd'}>
      <path d={shape.d} />
    </svg>
  );
}

function Navigation({ items, value, onChange }: NavProps) {
  const tabs = items.map(({ href, title, icon, slot }) => ({
    value: href,
    label: title,
    icon: <span data-icon-slot={slot}><Icon name={icon} size={28} /></span>
  }));
  return (
    <div data-xml-glass="nav">
      <GlassTabBar aria-label="主导航" items={tabs} value={value}
        className="[--tab-bar-accent:var(--selected)]" onValueChange={onChange}>
        {tabs.map(tab => (
          <GlassTabBarPanel key={tab.value} value={tab.value}
            className="sr-only" aria-details="xml-main" tabIndex={-1}>
            {tab.label}
          </GlassTabBarPanel>
        ))}
      </GlassTabBar>
    </div>
  );
}

function Tools({ label, items, size = 'md', iconsOnly = false, onAction }: ToolsProps) {
  return (
    <div data-xml-glass="tools">
      <GlassButtonGroup aria-label={label} size={size}
        className={iconsOnly ? 'bg-(--tool-glass) text-(color:--text)' : undefined}>
        {items.map(item => (
          <GlassButtonGroupItem key={item.id} reveal={iconsOnly ? undefined : item.label}
            aria-label={item.label} title={iconsOnly ? item.title || item.label : undefined}
            className={iconsOnly ? 'w-7 px-0!' : '[--glass-open:1]'}
            disabled={item.disabled} onClick={() => { if (!item.disabled) onAction(item.id); }}>
            <span className={item.danger ? 'block text-(color:--err)' : 'block'} data-icon-slot={item.slot}><Icon name={item.icon} size={size === 'sm' ? 14 : 16} /></span>
          </GlassButtonGroupItem>
        ))}
      </GlassButtonGroup>
    </div>
  );
}

function Action({ label, icon, slot, disabled, onclick }: ActionProps) {
  return (
    <div data-xml-glass="action">
      <GlassButton size="sm" icon={icon && <span className="block" data-icon-slot={slot}>
        <Icon name={icon} size={14} />
      </span>} iconPosition="start"
        material="tinted" className="border border-(--border) bg-(--tool-glass) text-(color:--text)"
        disabled={disabled} onClick={onclick}>
        {label}
      </GlassButton>
    </div>
  );
}

function Confirm({ portal, open, title, description, confirmLabel, cancelLabel, disabled,
  onConfirm, onCancel }: ConfirmProps & { portal: HTMLElement }) {
  const answered = useRef(false);
  useLayoutEffect(() => { answered.current = false; }, [open]);
  return (
    <GlassDialog alert open={open} container={portal}
      onOpenChange={(next, details) => {
        if (next || !open || answered.current) return;
        answered.current = true;
        if (details.returnValue === 'confirm' && !disabled) onConfirm();
        else onCancel();
      }}>
      <GlassDialogContent>
        <GlassDialogTitle>{title}</GlassDialogTitle>
        {description && <GlassDialogDescription className="min-h-0 overflow-y-auto wrap-anywhere">{description}</GlassDialogDescription>}
        <GlassDialogFooter>
          <GlassDialogClose value="cancel">{cancelLabel || '取消'}</GlassDialogClose>
          <GlassDialogClose variant="solid" value="confirm" disabled={disabled}
            className="bg-(--action)! text-(color:--on-action)!">
            {confirmLabel}
          </GlassDialogClose>
        </GlassDialogFooter>
      </GlassDialogContent>
    </GlassDialog>
  );
}

// Svelte owns the route, settings and actions. Keep the React root across updates
// so a route change preserves the lens's current motion and the keyboard roving tab.
function mount<P>(container: HTMLElement, props: P, render: (props: P) => ReactNode,
  portal?: HTMLElement): GlassMount<P> {
  const root = createRoot(container);
  let active = true;
  const update = (next: P) => { if (active) root.render(render(next)); };
  update(props);
  return {
    update,
    destroy() {
      if (!active) return;
      active = false;
      root.unmount();
      portal?.remove();
    }
  };
}

export function mountNav(container: HTMLElement, props: NavProps) {
  return mount(container, props, next => <Navigation {...next} />);
}

export function mountTools(container: HTMLElement, props: ToolsProps) {
  return mount(container, props, next => <Tools {...next} />);
}

export function mountAction(container: HTMLElement, props: ActionProps) {
  return mount(container, props, next => <Action {...next} />);
}

export function mountConfirm(container: HTMLElement, props: ConfirmProps) {
  // Keep the backdrop and dialog in one scoped portal, outside scrolling or
  // transformed Svelte panes. UI SDK handles the top layer and focus restoration.
  const portal = document.createElement('div');
  portal.dataset.xmlGlass = 'confirm';
  return mount(container, props, next => {
    if (next.open && !portal.isConnected) document.body.append(portal);
    return <Confirm {...next} portal={portal} />;
  }, portal);
}
