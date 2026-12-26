import { createRoot } from 'react-dom/client';
import { useLayoutEffect, useRef, type ReactNode } from 'react';
import { GlassButton, GlassButtonGroup, GlassButtonGroupItem } from '@/components/liquid-glass';
import { GlassTabBar, GlassTabBarPanel } from '@/components/liquid-glass/glass-tab-bar';
import {
  GlassDialog, GlassDialogClose, GlassDialogContent, GlassDialogDescription,
  GlassDialogFooter, GlassDialogTitle
} from '@/components/liquid-glass/glass-dialog';
import { paths } from '$lib/pcl-icons';
import './glass.css';

export type GlassMount<P> = { update(next: P): void; destroy(): void };
export type NavProps = {
  items: readonly { href: string; title: string; icon: string; slot?: string }[];
  value: string;
  onChange(href: string): void;
};
export type ToolsProps = {
  label: string;
  items: readonly { id: string; label: string; icon: string; slot?: string; disabled?: boolean }[];
  size?: 'sm' | 'md';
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
  const icon = paths[name] ?? paths.more;
  return (
    <svg aria-hidden="true" viewBox={icon.box} width={size} height={size}
      fill="currentColor" fillRule={icon.nonzero ? 'nonzero' : 'evenodd'}>
      <path d={icon.d} />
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

function Tools({ label, items, size = 'md', onAction }: ToolsProps) {
  return (
    <div data-xml-glass="tools">
      <GlassButtonGroup aria-label={label} size={size}>
        {items.map(item => (
          <GlassButtonGroupItem key={item.id} reveal={item.label} className="[--glass-open:1]"
            disabled={item.disabled} onClick={() => onAction(item.id)}>
            <span className="block" data-icon-slot={item.slot}><Icon name={item.icon} size={size === 'sm' ? 14 : 16} /></span>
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
        material="tinted" className="border border-(--border) bg-(--content-solid) text-(color:--text)"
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
