<!-- v1.1.0 -->
One space can now have agents on several machines, even side by side in one tab.

- **One space, several machines.** Start an agent on another machine from inside a space with +, or choose **Join with…** in the menu of a space to make two existing ones one. They share one name and one tab bar. Each agent keeps running on its own machine, and **Take … out** makes a part a space of its own again. Apollo never joins two spaces by itself.
- **Several machines in one tab.** Drag a tab of another machine into a tab here, or use **Move tab into…** and **Move pane to…**. The header of each pane says its machine, and a tab with a pane on another machine has a small server sign.
- **Group the sidebar by machine or by space.** The button at the top of the sidebar, or Cmd+Shift+G (Windows and Linux: Ctrl+Shift+G). By space, an agent on another machine shows the name of the machine; by machine, it shows the name of its space. Your tabs and panes stay as they are. By machine stays the default, and the machine you work on has the same frame as the active space.
- **When a line is lost**, only the panes of that machine are dimmed and say so. Their agents run on, and all is back when the line is. Closing a space, a tab or a pane says what ends now, what ends when the machine is back, and what runs on, and asks again when that changed meanwhile. When something you typed meanwhile could not be sent, a notice names the pane, and a click on it goes there.
- **Move a tab into another tab.** Drag it onto a pane, or use **Move tab into…**. Its splits stay, and nothing stops.
- **Drag a pane onto a tab:** it opens, and you choose the place. Let go on **+** and the pane gets a tab of its own. Esc puts everything back.
- **Move a pane** left, right, up or down with Cmd+Option+Shift and an arrow (Windows and Linux: Alt+Shift+H, J, K, L). Every arrangement can be reached step by step. These keys swapped two panes before; that is in the palette now. If you changed your keys, yours stay.
- **The pane you type in is the bright one.** Its frame is gone, and the others are dimmed.
- **Helpers of closed agents.** An agent whose starter was closed while its machine was away stays visible as "Starter closed", and you keep it as a tab or end it.

Spaces of several machines work with this computer and machines over SSH, not yet with devices of an Apollo Network. An older Apollo shows the parts as separate spaces and ends nothing.

It needs apollo-core 0.1.4 or newer on this computer. With an older one, Apollo offers to update it.
