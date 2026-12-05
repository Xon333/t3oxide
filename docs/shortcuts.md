# Input and focus

| Action | Input |
| --- | --- |
| Open keyboard help | `?` while browsing or reading, F8 in any view |
| Find a conversation from the launcher | `/` |
| Run a scratchpad pointer or stage a note | Ctrl+Enter or **Run** |
| Close the Scratchpad float or return from the expanded editor | Esc |
| Open the backlog from the expanded Scratchpad | Cmd+B or **Backlog** |
| Save the staged note to the local backlog | **Capture locally** |
| Move between transcript cards | Left or Right when the transcript has focus |
| Expand or fold a selected card | `e`, or Enter on a tool group |
| Review the selected pending request | Enter or `r` |
| Find actions | Ctrl+P or F1 |
| Switch conversation | Ctrl+F or `/search` |
| Search native content | Choose **Search T3** in Switch |
| Toggle Threads in a conversation | F3 or `/browse` |
| Expand More pins, Needs you or Projects | Click the Threads row, or select it and press Enter |
| Change the theme | Search **Theme** in Actions or use `/theme` |
| Review requests across projects | F2 or `/needs-you` |
| Review requests for this conversation | Ctrl+Y or `/requests` |
| Open Details | F4 or `/details` |
| Open Activity | F5 or `/activity` |
| Find in loaded messages | Search **Find** in Actions or use `/find` |
| Earlier messages or latest live view | Alt+Page Up or Alt+End |
| Focus the next or previous control | Tab or Shift+Tab |
| Scroll the focused transcript | Up, Down, Page Up or Page Down |
| Insert a newline | Enter |
| Send | Ctrl+Enter, Ctrl+] or Ctrl+\ |
| Attach an image file | Ctrl+G or **Attach image** |
| Paste a local macOS bitmap | Cmd+V when the terminal forwards an empty paste, or Ctrl+Alt+V |
| Request Stop and hold the queue | Ctrl+S |
| Settle or restore | Ctrl+T |
| Copy the whole draft | Ctrl+Alt+C outside pickers |
| Save and close the view | Ctrl+Q or `/quit` |

Actions starts with Switch, New and controls for the current view. Type a name
or keyword for more actions. Longer choice lists also filter as you type. Open **Model** to stage model, effort and speed.
Choose **Apply selection** to save the change. Search for Recovery to inspect
retained operations.

The Threads panel starts closed in a conversation. In Rex, Details and Activity open as native floats where available.
Search for **Rex** in Actions to open the highlighted conversation in a tab,
split or float. Rex focuses an existing writable pane for the same source.
Close a native tab or pane through Rex. Drafts remain available when reopened.

Typing `/` at the start of the prompt offers matching actions. Use Up or Down
and Enter to select one. Esc leaves unsent text in place, and `//` sends
literal slash text. Pasted text stays literal. Search **Enter command** in
Actions when a command takes arguments.

Rex keeps Cmd+Enter for its pane command. In configured Rex clients, open
**Enter T3oxide Editing** from the Rex Command Palette to forward Cmd+A and
Cmd+C to the focused editor. Press Esc before leaving the editor or switching
panes. Other terminals can use Ctrl+A and Ctrl+C where forwarded.

## Recovery

A closed client detaches from native work. Only an explicit Stop can request
interruption. Recovery retains the original operation ID and exact payload.
Inspect the payload or reconcile the operation before issuing a replacement.
The Stop lane stays available independently. [State and recovery](state-recovery.md)

## From Codex CLI to t3oxide

| In Codex CLI | In t3oxide |
| --- | --- |
| `/resume` picks a saved Codex session | Press Ctrl+F to switch T3 conversations. |
| `/model` changes the model | Open **Model** in Actions to choose the model and effort. |
| `/diff` shows working tree changes | Expand a transcript diff card to read changes reported by T3. For the working tree, run `leaf diff` in the checkout. |
| `/review` starts a Codex review | Select a PR row for its GitHub link. To inspect its code and checks in another terminal, run `leaf pr <PR-URL>`. |

[Codex CLI slash commands](https://developers.openai.com/codex/cli/slash-commands/)
