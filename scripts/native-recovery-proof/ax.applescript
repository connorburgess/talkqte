-- Reads and presses the controls of a running app through macOS accessibility.
--
--   osascript ax.applescript dump  <bundle id>
--   osascript ax.applescript press <bundle id> <button name> <only|first|last>
--   osascript ax.applescript menu  <bundle id> <menu item name>
--
-- Prints one record per element: role, name, description, value and enabled,
-- separated by character 31, records by character 30. Text only: it takes no
-- picture of the screen. `press` and `menu` fail when the control is missing.
on field(e, what)
	tell application "System Events"
		try
			if what is "role" then return (role of e) as text
			if what is "name" then return (name of e) as text
			if what is "description" then return (description of e) as text
			if what is "value" then return (value of e) as text
			if what is "enabled" then return (enabled of e) as text
		end try
	end tell
	return ""
end field

on run argv
	set mode to item 1 of argv
	set bundleId to item 2 of argv
	set wanted to ""
	set which to "only"
	if mode is not "dump" then set wanted to item 3 of argv
	if mode is "press" then set which to item 4 of argv
	set US to character id 31
	set RS to character id 30
	set out to ""
	set hits to {}
	with timeout of 300 seconds
		tell application "System Events"
			set procs to (application processes whose bundle identifier is bundleId)
			if (count of procs) is 0 then error "no process with bundle identifier " & bundleId number 2
			set p to item 1 of procs
			try
				set frontmost of p to true
			end try
			if mode is "menu" then
				repeat with bar in (menu bar items of menu bar 1 of p)
					try
						repeat with entry in (menu items of menu 1 of bar)
							if my field(entry, "name") is wanted then
								click entry
								return "CHOSE" & US & wanted
							end if
						end repeat
					end try
				end repeat
				error "no menu item named " & wanted number 3
			end if
			set out to out & "PROCESS" & US & (name of p) & US & ((frontmost of p) as text) & US & ((count of windows of p) as text) & RS
			try
				repeat with bar in (menu bar items of menu bar 1 of p)
					set out to out & "MENU" & US & my field(bar, "name") & RS
				end repeat
			end try
			repeat with w in (windows of p)
				set out to out & "WINDOW" & US & my field(w, "name") & RS
				set els to {}
				try
					set els to entire contents of w
				end try
				repeat with e in els
					set r to my field(e, "role")
					set n to my field(e, "name")
					set d to my field(e, "description")
					set out to out & r & US & n & US & d & US & my field(e, "value") & US & my field(e, "enabled") & RS
					if mode is "press" and r is "AXButton" and (n is wanted or d is wanted) then set end of hits to contents of e
				end repeat
			end repeat
			if mode is "press" then
				set found to count of hits
				if found is 0 then error "no button named " & wanted number 3
				if found > 1 and which is "only" then error ((found as text) & " buttons named " & wanted) number 4
				if which is "last" then
					set target to item found of hits
				else
					set target to item 1 of hits
				end if
				if my field(target, "enabled") is "false" then error "the button named " & wanted & " is disabled" number 5
				perform action "AXPress" of target
				return "PRESSED" & US & wanted & US & (found as text)
			end if
		end tell
	end timeout
	return out
end run
