import type { ComponentProps } from "react"
import * as CommandPrimitive from "@ui-sdk/react/command"
import { createCommandController, type CommandData } from "@ui-sdk/react/command"
import { cn } from "cn"

function Command({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.Command>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.Command
      className={cn(
        "flex h-full w-full flex-col overflow-hidden rounded-xl bg-popover text-popover-foreground",
        className
      )}
      {...props}
    />
  )
}

function CommandInput({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandInput>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandInput
      className={cn("w-full bg-transparent text-sm outline-none", className)}
      {...props}
    />
  )
}

function CommandList({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandList>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandList
      className={cn("overflow-x-hidden overflow-y-auto", className)}
      {...props}
    />
  )
}

function CommandEmpty({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandEmpty>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandEmpty
      className={cn("py-6 text-center text-sm text-muted-foreground", className)}
      {...props}
    />
  )
}

function CommandGroup({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandGroup>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandGroup
      className={cn("overflow-hidden text-foreground", className)}
      {...props}
    />
  )
}

function CommandGroupLabel({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandGroupLabel>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandGroupLabel
      className={cn("px-2 py-1.5 text-xs font-medium text-muted-foreground", className)}
      {...props}
    />
  )
}

function CommandItem({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandItem>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandItem
      className={cn(
        "relative flex cursor-default items-center gap-2 rounded-lg px-2 py-1.5 text-sm outline-none select-none data-disabled:pointer-events-none data-disabled:opacity-50",
        className
      )}
      {...props}
    />
  )
}

function CommandItemIcon({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandItemIcon>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandItemIcon
      className={cn("shrink-0 text-muted-foreground [&_svg]:size-4", className)}
      {...props}
    />
  )
}

function CommandItemText({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandItemText>, "className"> & {
  className?: string
}) {
  return <CommandPrimitive.CommandItemText className={cn(className)} {...props} />
}

function CommandSeparator({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandSeparator>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandSeparator
      className={cn("-mx-1 h-px bg-border", className)}
      {...props}
    />
  )
}

function CommandShortcut({
  className,
  ...props
}: Omit<ComponentProps<typeof CommandPrimitive.CommandShortcut>, "className"> & {
  className?: string
}) {
  return (
    <CommandPrimitive.CommandShortcut
      className={cn("ml-auto text-xs tracking-widest text-muted-foreground", className)}
      {...props}
    />
  )
}

export {
  Command,
  CommandEmpty,
  CommandGroup,
  CommandGroupLabel,
  CommandInput,
  CommandItem,
  CommandItemIcon,
  CommandItemText,
  CommandList,
  CommandSeparator,
  CommandShortcut,
  createCommandController,
  type CommandData,
}
