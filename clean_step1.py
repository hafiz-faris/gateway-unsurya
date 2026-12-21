
import re

def remove_block(lines, func_name):
    new_lines = []
    i = 0
    while i < len(lines):
        match = re.search(r'(?:pub )?(?:struct|enum|async fn|fn)\s+' + func_name, lines[i])
        if match:
            # Lewati sampai brace count 0
            brace_count = 0
            started = False
            while i < len(lines):
                brace_count += lines[i].count('{')
                brace_count -= lines[i].count('}')
                if brace_count > 0: started = True
                i += 1
                if started and brace_count == 0: break
            continue
        new_lines.append(lines[i])
        i += 1
    return new_lines

with open('src/main.rs', 'r') as f:
    lines = f.readlines()

# Hanya hapus NineRouter* (structs)
targets = ['NineRouterRequest', 'ChatMessage', 'NineRouterResponse', 'NineRouterChoice', 'NineRouterChoiceMessage']
for t in targets:
    lines = remove_block(lines, t)

with open('src/main.rs', 'w') as f:
    f.writelines(lines)
