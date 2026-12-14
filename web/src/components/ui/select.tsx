import {
  createContext,
  useContext,
  useMemo,
  useState,
  type ComponentProps,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react"
import * as SelectPrimitive from "@ui-sdk/react/select"
import { cn } from "cn"
import { CheckIcon, ChevronDownIcon } from "lucide-react"

const SelectContainerContext = createContext<{
  container: HTMLElement | null
  setContainer: Dispatch<SetStateAction<HTMLElement | null>>
} | null>(null)

function Select<T = string, Multiple extends boolean | undefined = false>(
  props: ComponentProps<typeof SelectPrimitive.Select<T, Multiple>>
) {
  const [container, setContainer] = useState<HTMLElement | null>(null)
  const value = useMemo(() => ({ container, setContainer }), [container])
  return (
    <SelectContainerContext value={value}>
      <SelectPrimitive.Select<T, Multiple> {...props} />
    </SelectContainerContext>
  )
}

function SelectGroup({
  className,
  ...props
}: ComponentProps<typeof SelectPrimitive.SelectGroup>) {
  return (
    <SelectPrimitive.SelectGroup
      className={cn("scroll-my-1.5 p-1", className)}
      {...props}
    />
  )
}

function SelectValue({
  className,
  ...props
}: ComponentProps<typeof SelectPrimitive.SelectValue>) {
  return (
    <SelectPrimitive.SelectValue
      className={cn("flex flex-1 text-left", className)}
      {...props}
    />
  )
}

function SelectTrigger({
  className,
  size = "default",
  children,
  ref,
  ...props
}: Omit<ComponentProps<typeof SelectPrimitive.SelectTrigger>, "children"> & {
  children?: ReactNode
  size?: "sm" | "default"
}) {
  const ctx = useContext(SelectContainerContext)
  return (
    <SelectPrimitive.SelectTrigger
      ref={node => {
        if (node && ctx) {
          const target =
            typeof node.closest === "function"
              ? node.closest<HTMLElement>(
                  '[data-slot="dialog-content"], [data-slot="alert-dialog-content"]'
                ) ?? document.body
              : typeof document !== "undefined"
                ? document.body
                : null
          ctx.setContainer(prev => (prev === target ? prev : target))
        }
        if (typeof ref === "function") return ref(node)
        if (ref) ref.current = node
      }}
      data-size={size}
      className={cn(
        "flex w-fit items-center justify-between gap-1.5 rounded-2xl border border-transparent bg-input/50 px-3 py-2 text-sm whitespace-nowrap transition-[color,box-shadow] duration-200 outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/30 disabled:cursor-not-allowed disabled:opacity-50 aria-invalid:border-destructive aria-invalid:ring-3 aria-invalid:ring-destructive/20 data-placeholder:text-muted-foreground data-[size=default]:h-8 data-[size=sm]:h-7 *:data-[slot=select-value]:line-clamp-1 *:data-[slot=select-value]:flex *:data-[slot=select-value]:items-center *:data-[slot=select-value]:gap-1.5 dark:aria-invalid:border-destructive/50 dark:aria-invalid:ring-destructive/40 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4",
        className
      )}
      {...props}
    >
      {children}
      <ChevronDownIcon className="pointer-events-none size-4 text-muted-foreground" />
    </SelectPrimitive.SelectTrigger>
  )
}

function SelectContent({
  className,
  side = "bottom",
  sideOffset = 4,
  align = "center",
  alignOffset = 0,
  alignItemWithTrigger = true,
  container,
  ...props
}: ComponentProps<typeof SelectPrimitive.SelectContent>) {
  const ctx = useContext(SelectContainerContext)
  return (
    <SelectPrimitive.SelectContent
      container={container !== undefined ? container : ctx?.container}
      side={side}
      sideOffset={sideOffset}
      align={align}
      alignOffset={alignOffset}
      alignItemWithTrigger={alignItemWithTrigger}
      data-align-trigger={alignItemWithTrigger}
      className={cn(
        "relative max-h-(--available-height) min-w-[max(9rem,var(--anchor-width))] origin-(--transform-origin) overflow-x-hidden overflow-y-auto rounded-2xl bg-popover text-popover-foreground shadow-lg ring-1 ring-foreground/5 transition-none duration-100 data-[align-trigger=true]:animate-none data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 dark:ring-foreground/10 data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:zoom-out-95",
        className
      )}
      {...props}
    />
  )
}

function SelectLabel({
  className,
  ...props
}: ComponentProps<typeof SelectPrimitive.SelectGroupLabel>) {
  return (
    <SelectPrimitive.SelectGroupLabel
      className={cn("px-2 py-1 text-xs text-muted-foreground", className)}
      {...props}
    />
  )
}

function SelectItem({
  className,
  children,
  ...props
}: Omit<ComponentProps<typeof SelectPrimitive.SelectItem>, "children"> & {
  children?: ReactNode
}) {
  return (
    <SelectPrimitive.SelectItem
      className={cn(
        "relative flex min-h-7 w-full cursor-default items-center gap-2 rounded-xl py-1.5 pr-8 pl-2 text-sm outline-hidden select-none focus:bg-accent focus:text-accent-foreground not-data-[variant=destructive]:focus:**:text-accent-foreground data-disabled:pointer-events-none data-disabled:opacity-50 [&_svg]:pointer-events-none [&_svg]:shrink-0 [&_svg:not([class*='size-'])]:size-4 *:[span]:last:flex *:[span]:last:items-center *:[span]:last:gap-2",
        className
      )}
      {...props}
    >
      <SelectPrimitive.SelectItemText className="flex flex-1 min-w-0 gap-2">
        {/* SelectItemText renders text only. Pass anything else as a function so it renders as written. */}
        {typeof children === "string" ? children : () => children}
      </SelectPrimitive.SelectItemText>
      <SelectPrimitive.SelectItemIndicator className="pointer-events-none absolute right-2 flex size-4 items-center justify-center">
        <CheckIcon className="pointer-events-none" />
      </SelectPrimitive.SelectItemIndicator>
    </SelectPrimitive.SelectItem>
  )
}

export {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
}
