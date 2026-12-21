
import re

def get_block_range(lines, start_idx):
    brace_count = 0
    started = False
    for i in range(start_idx, len(lines)):
        brace_count += lines[i].count('{')
        brace_count -= lines[i].count('}')
        if brace_count > 0: started = True
        if started and brace_count == 0:
            return start_idx, i
    return None, None

def remove_blocks(file_path, target_names):
    with open(file_path, 'r') as f:
        lines = f.readlines()
    
    new_lines = []
    i = 0
    while i < len(lines):
        match = re.search(r'(?:pub )?(?:struct|enum|async fn|fn)\s+(\w+)', lines[i])
        if match and match.group(1) in target_names:
            start, end = get_block_range(lines, i)
            if start is not None:
                i = end + 1
                continue
        new_lines.append(lines[i])
        i += 1
    
    with open(file_path, 'w') as f:
        f.writelines(new_lines)

# Target fungsi/struct yang sudah dipindah
targets = [
    'NineRouterRequest', 'ChatMessage', 'NineRouterResponse', 'NineRouterChoice', 'NineRouterChoiceMessage', 
    'call_9router_with_prompt', 'AppState', 'AuthState', 'HybridIntent', 
    'extract_nim_candidate', 'find_mahasiswa_by_nim', 'query_keuangan_mysql', 'query_akademik_mysql',
    'build_cache_key', 'sha256_hex', 'format_rupiah', 'parse_stream_entries', 'value_to_string',
    'sanitize_project_rel_path', 'backup_file_path', 'strip_code_fences', 'run_cargo_check', 'handle_admin_code_prompt'
]

remove_blocks('src/main.rs', targets)
