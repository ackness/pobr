import {
  createContext,
  useCallback,
  useContext,
  useMemo,
  useState,
  type ComponentProps,
  type Dispatch,
  type ReactNode,
  type SetStateAction,
} from "react"
import * as TooltipPrimitive from "@ui-sdk/react/tooltip"
import { cn } from "cn"

const TooltipDelayContext = createContext<number | undefined>(undefined)

const TooltipContainerContext = createContext<{
  container: HTMLElement | null
  setContainer: Dispatch<SetStateAction<HTMLElement | null>>
} | null>(null)

function TooltipProvider({
  delayDuration = 0,
  children,
}: {
  delayDuration?: number
  children?: ReactNode
}) {
  return (
    <TooltipDelayContext value={delayDuration}>
      {children}
    </TooltipDelayContext>
  )
}

function Tooltip({
  delay,
  ...props
}: ComponentProps<typeof TooltipPrimitive.Tooltip>) {
  const inheritedDelay = useContext(TooltipDelayContext)
  const [container, setContainer] = useState<HTMLElement | null>(null)
  const containerValue = useMemo(() => ({ container, setContainer }), [container])
  return (
    <TooltipContainerContext value={containerValue}>
      <TooltipPrimitive.Tooltip
        delay={delay ?? inheritedDelay ?? 0}
        {...props}
      />
    </TooltipContainerContext>
  )
}

function TooltipTrigger({
  ref,
  ...props
}: ComponentProps<typeof TooltipPrimitive.TooltipTrigger>) {
  const setContainer = useContext(TooltipContainerContext)?.setContainer
  const composedRef = useCallback(
    (node: HTMLButtonElement | null) => {
      if (node && setContainer) {
        const target =
          typeof node.closest === "function"
            ? node.closest<HTMLElement>(
                '[data-slot="dialog-content"], [data-slot="alert-dialog-content"]'
              ) ?? document.body
            : typeof document !== "undefined"
              ? document.body
              : null
        setContainer(prev => (prev === target ? prev : target))
      }
      if (typeof ref === "function") return ref(node)
      if (ref) ref.current = node
    },
    [setContainer, ref]
  )
  return <TooltipPrimitive.TooltipTrigger ref={composedRef} {...props} />
}

function TooltipContent({
  className,
  side = "top",
  sideOffset = 4,
  align = "center",
  alignOffset = 0,
  container,
  children,
  ...props
}: Omit<ComponentProps<typeof TooltipPrimitive.TooltipContent>, "children"> & {
  children?: ReactNode
}) {
  const ctx = useContext(TooltipContainerContext)
  return (
    <TooltipPrimitive.TooltipContent
      container={container !== undefined ? container : (ctx?.container ?? undefined)}
      side={side}
      sideOffset={sideOffset}
      align={align}
      alignOffset={alignOffset}
      className={cn(
        "inline-flex w-fit max-w-xs origin-(--transform-origin) items-center gap-1.5 rounded-xl bg-foreground px-3 py-1.5 text-xs text-background has-data-[slot=kbd]:pr-1.5 data-starting-style:opacity-0 data-[side=bottom]:slide-in-from-top-2 data-[side=left]:slide-in-from-right-2 data-[side=right]:slide-in-from-left-2 data-[side=top]:slide-in-from-bottom-2 **:data-[slot=kbd]:relative **:data-[slot=kbd]:isolate **:data-[slot=kbd]:z-50 **:data-[slot=kbd]:rounded-lg data-open:animate-in data-open:fade-in-0 data-open:zoom-in-95 data-closed:animate-out data-closed:fade-out-0 data-closed:fill-mode-forwards data-closed:zoom-out-95",
        className
      )}
      {...props}
    >
      {children}
      <TooltipPrimitive.TooltipArrow className="size-2.5 translate-y-[calc(-50%-2px)] rotate-45 rounded-[2px] bg-foreground fill-foreground data-[side=bottom]:top-1 data-[side=left]:top-1/2! data-[side=left]:-right-1 data-[side=left]:translate-x-[-1.5px] data-[side=left]:-translate-y-1/2 data-[side=right]:top-1/2! data-[side=right]:-left-1 data-[side=right]:translate-x-[1.5px] data-[side=right]:-translate-y-1/2 data-[side=top]:-bottom-2.5" />
    </TooltipPrimitive.TooltipContent>
  )
}

export { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger }
