
import re

with open('src/main.rs', 'r') as f:
    lines = f.readlines()

campus_funcs = []
shared_funcs = []
new_lines = []
skip_until = 0

i = 0
while i < len(lines):
    line = lines[i]
    if skip_until > 0 and i < skip_until:
        i += 1
        continue
    
    # Deteksi fungsi
    match = re.search(r'fn\s+(\w+)', line)
    if match and match.group(1) in ['extract_nim_candidate', 'find_mahasiswa_by_nim', 'query_keuangan_mysql', 'query_akademik_mysql', 'build_cache_key', 'sha256_hex', 'format_rupiah', 'parse_stream_entries', 'value_to_string']:
        func_name = match.group(1)
        # Ekstrak body
        body = [line]
        brace_count = line.count('{') - line.count('}')
        j = i + 1
        while j < len(lines) and brace_count != 0:
            body.append(lines[j])
            brace_count += lines[j].count('{')
            brace_count -= lines[j].count('}')
            j += 1
        body.append(lines[j]) if j < len(lines) else None
        
        if func_name in ['extract_nim_candidate', 'find_mahasiswa_by_nim', 'query_keuangan_mysql', 'query_akademik_mysql']:
            campus_funcs.append("pub " + "".join(body))
        else:
            shared_funcs.append("pub " + "".join(body))
        
        i = j + 1
        continue
    
    new_lines.append(line)
    i += 1

with open('src/main.rs', 'w') as f:
    f.writelines(new_lines)

with open('src/modules/campus/service.rs', 'a') as f:
    f.write("\n\n" + "\n".join(campus_funcs))

with open('src/shared/utils.rs', 'a') as f:
    f.write("\n\n" + "\n".join(shared_funcs))
