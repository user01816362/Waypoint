#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    namespace
    {
        bool IsAsciiAlpha(unsigned char byte) noexcept
        {
            return (byte >= 'a' && byte <= 'z') || (byte >= 'A' && byte <= 'Z');
        }

        bool IsAsciiAlnum(unsigned char byte) noexcept
        {
            return IsAsciiAlpha(byte) || (byte >= '0' && byte <= '9');
        }

        char ToLowerAscii(unsigned char byte) noexcept
        {
            return (byte >= 'A' && byte <= 'Z')
                ? static_cast<char>(byte - 'A' + 'a')
                : static_cast<char>(byte);
        }

        std::string_view TrimAsciiWhitespace(std::string_view input) noexcept
        {
            auto const is_space = [](char ch) noexcept
            {
                return ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n';
            };
            while (!input.empty() && is_space(input.front()))
            {
                input.remove_prefix(1U);
            }
            while (!input.empty() && is_space(input.back()))
            {
                input.remove_suffix(1U);
            }
            return input;
        }

        std::string_view StripDllSuffix(std::string_view name) noexcept
        {
            if (name.size() > 4U)
            {
                auto const suffix = name.substr(name.size() - 4U);
                if (suffix[0] == '.'
                    && (suffix[1] == 'd' || suffix[1] == 'D')
                    && (suffix[2] == 'l' || suffix[2] == 'L')
                    && (suffix[3] == 'l' || suffix[3] == 'L'))
                {
                    return name.substr(0U, name.size() - 4U);
                }
            }
            return name;
        }

        bool EqualsAsciiIgnoreCase(std::string_view lhs, std::string_view rhs) noexcept
        {
            if (lhs.size() != rhs.size())
            {
                return false;
            }
            for (std::size_t idx = 0U; idx < lhs.size(); ++idx)
            {
                if (ToLowerAscii(static_cast<unsigned char>(lhs[idx]))
                    != ToLowerAscii(static_cast<unsigned char>(rhs[idx])))
                {
                    return false;
                }
            }
            return true;
        }

        bool IsValidEnvKey(std::string_view key) noexcept
        {
            constexpr std::size_t max_env_key_bytes = 64U;
            if (key.empty() || key.size() > max_env_key_bytes)
            {
                return false;
            }
            auto const first = static_cast<unsigned char>(key.front());
            if (!(IsAsciiAlpha(first) || first == '_'))
            {
                return false;
            }
            return std::all_of(key.begin(), key.end(), [](char ch) noexcept
            {
                auto const byte = static_cast<unsigned char>(ch);
                return IsAsciiAlnum(byte) || byte == '_';
            });
        }

        std::optional<std::pair<std::string, std::string>> SplitEnvAssignment(std::string_view token)
        {
            auto const eq = token.find('=');
            if (eq == std::string_view::npos)
            {
                return std::nullopt;
            }
            auto const key = token.substr(0U, eq);
            if (!IsValidEnvKey(key))
            {
                return std::nullopt;
            }
            return std::pair<std::string, std::string>{
                std::string(key),
                std::string(token.substr(eq + 1U))
            };
        }

        std::string NormalizeDllOverrideForPreview(std::string_view raw)
        {
            auto const trimmed = TrimAsciiWhitespace(raw);
            if (trimmed.empty())
            {
                return {};
            }
            auto const base = StripDllSuffix(trimmed);
            std::string normalized;
            normalized.reserve(base.size());
            for (char ch : base)
            {
                auto const byte = static_cast<unsigned char>(ch);
                if (byte < 0x20U || byte == 0x7FU)
                {
                    return {};
                }
                normalized.push_back(ToLowerAscii(byte));
            }
            return normalized;
        }

        bool IsSafeBareLaunchToken(std::string_view token) noexcept
        {
            if (token.empty() || token == "%command%")
            {
                return false;
            }
            return std::all_of(token.begin(), token.end(), [](char ch) noexcept
            {
                auto const byte = static_cast<unsigned char>(ch);
                return IsAsciiAlnum(byte)
                    || byte == '-' || byte == '_' || byte == '.'
                    || byte == '/' || byte == ':' || byte == '+' || byte == '@';
            });
        }

        std::string EscapeDoubleQuotedLaunchValue(std::string_view value)
        {
            std::string escaped;
            escaped.reserve(value.size());
            for (char ch : value)
            {
                if (ch == '"' || ch == '\\' || ch == '$' || ch == '`')
                {
                    escaped.push_back('\\');
                }
                escaped.push_back(ch);
            }
            return escaped;
        }

        std::string FormatLaunchToken(std::string_view token)
        {
            if (IsSafeBareLaunchToken(token))
            {
                return std::string(token);
            }
            return "\"" + EscapeDoubleQuotedLaunchValue(token) + "\"";
        }

        void MergeWineDllOverride(std::map<std::string, std::string>& env_vars, std::string const& dll)
        {
            auto const dll_eq = dll.find('=');
            auto const dll_name = StripDllSuffix(TrimAsciiWhitespace(
                dll_eq == std::string::npos ? std::string_view(dll) : std::string_view(dll).substr(0U, dll_eq)));
            auto& entry = env_vars["WINEDLLOVERRIDES"];
            bool already_present{};
            std::size_t start{};
            while (start <= entry.size())
            {
                auto const semi = entry.find(';', start);
                auto const segment = semi == std::string::npos
                    ? std::string_view(entry).substr(start)
                    : std::string_view(entry).substr(start, semi - start);
                auto const eq = segment.find('=');
                auto const name = TrimAsciiWhitespace(
                    eq == std::string_view::npos ? segment : segment.substr(0U, eq));
                if (!name.empty() && !dll_name.empty() && EqualsAsciiIgnoreCase(StripDllSuffix(name), dll_name))
                {
                    already_present = true;
                    break;
                }
                if (semi == std::string::npos)
                {
                    break;
                }
                start = semi + 1U;
            }
            if (!already_present)
            {
                if (!entry.empty() && entry.back() != ';')
                {
                    entry.push_back(';');
                }
                entry += dll;
                if (dll_eq == std::string::npos)
                {
                    entry += "=n,b";
                }
            }
        }

        std::string FormatLiveSteamLaunchOptionsPreview(
            std::string_view raw_args,
            std::string_view raw_dll,
            std::string_view suggested_dll,
            bool proton_detected)
        {
            struct LexToken
            {
                std::string text;
                bool quoted_prefix{};
            };
            enum class QuoteState
            {
                Unquoted,
                Single,
                Double
            };

            std::vector<LexToken> tokens;
            std::string current;
            bool in_token{};
            bool quoted_prefix{};
            bool seen_equals{};
            QuoteState state = QuoteState::Unquoted;

            for (std::size_t idx = 0U; idx < raw_args.size(); ++idx)
            {
                char const ch = raw_args[idx];
                auto const byte = static_cast<unsigned char>(ch);
                if (byte < 0x20U || byte == 0x7FU)
                {
                    continue;
                }
                if (state == QuoteState::Unquoted)
                {
                    if (ch == ' ' || ch == '\t')
                    {
                        if (in_token)
                        {
                            tokens.push_back(LexToken{ std::move(current), quoted_prefix });
                            current.clear();
                            in_token = false;
                            quoted_prefix = false;
                            seen_equals = false;
                        }
                        continue;
                    }
                    if (ch == '\'')
                    {
                        in_token = true;
                        if (!seen_equals) quoted_prefix = true;
                        state = QuoteState::Single;
                    }
                    else if (ch == '"')
                    {
                        in_token = true;
                        if (!seen_equals) quoted_prefix = true;
                        state = QuoteState::Double;
                    }
                    else if (ch == '\\' && (idx + 1U) < raw_args.size())
                    {
                        char const next = raw_args[++idx];
                        in_token = true;
                        if (next == ' ' || next == '"' || next == '\'' || next == '\\')
                        {
                            current.push_back(next);
                        }
                        else
                        {
                            current.push_back('\\');
                            current.push_back(next);
                        }
                    }
                    else
                    {
                        in_token = true;
                        if (ch == '=') seen_equals = true;
                        current.push_back(ch);
                    }
                }
                else if (state == QuoteState::Single)
                {
                    if (ch == '\'')
                    {
                        state = QuoteState::Unquoted;
                    }
                    else
                    {
                        current.push_back(ch);
                    }
                }
                else
                {
                    if (ch == '"')
                    {
                        state = QuoteState::Unquoted;
                    }
                    else if (ch == '\\' && (idx + 1U) < raw_args.size())
                    {
                        char const next = raw_args[++idx];
                        if (next == '"' || next == '\\')
                        {
                            current.push_back(next);
                        }
                        else
                        {
                            current.push_back('\\');
                            current.push_back(next);
                        }
                    }
                    else
                    {
                        current.push_back(ch);
                    }
                }
            }
            if (in_token)
            {
                tokens.push_back(LexToken{ std::move(current), quoted_prefix });
            }

            std::optional<std::size_t> command_index;
            for (std::size_t idx = 0U; idx < tokens.size(); ++idx)
            {
                if (!tokens[idx].quoted_prefix && tokens[idx].text == "%command%")
                {
                    command_index = idx;
                    break;
                }
            }

            std::map<std::string, std::string> env_vars;
            std::vector<std::string> wrapper_prefix;
            std::vector<std::string> args;

            if (command_index)
            {
                bool in_wrapper{};
                for (std::size_t idx = 0U; idx < *command_index; ++idx)
                {
                    auto const& tok = tokens[idx];
                    if (!in_wrapper && !tok.quoted_prefix)
                    {
                        if (auto env_pair = SplitEnvAssignment(tok.text))
                        {
                            env_vars[std::move(env_pair->first)] = std::move(env_pair->second);
                            continue;
                        }
                    }
                    in_wrapper = true;
                    wrapper_prefix.push_back(tok.text);
                }
                for (std::size_t idx = *command_index + 1U; idx < tokens.size(); ++idx)
                {
                    args.push_back(tokens[idx].text);
                }
            }
            else
            {
                bool in_args{};
                for (auto const& tok : tokens)
                {
                    if (!in_args && !tok.quoted_prefix)
                    {
                        if (auto env_pair = SplitEnvAssignment(tok.text))
                        {
                            env_vars[std::move(env_pair->first)] = std::move(env_pair->second);
                            continue;
                        }
                    }
                    in_args = true;
                    args.push_back(tok.text);
                }
            }

            auto effective_dll = NormalizeDllOverrideForPreview(raw_dll);
            if (effective_dll.empty() && proton_detected)
            {
                effective_dll = NormalizeDllOverrideForPreview(suggested_dll);
            }
            if (!effective_dll.empty())
            {
                MergeWineDllOverride(env_vars, effective_dll);
            }

            if (env_vars.empty() && wrapper_prefix.empty() && args.empty())
            {
                return {};
            }

            std::string preview;
            auto append_part = [&preview](std::string_view part)
            {
                if (!preview.empty())
                {
                    preview.push_back(' ');
                }
                preview.append(part);
            };

            for (auto const& [key, value] : env_vars)
            {
                if (IsSafeBareLaunchToken(value))
                {
                    append_part(key + "=" + value);
                }
                else
                {
                    append_part(key + "=\"" + EscapeDoubleQuotedLaunchValue(value) + "\"");
                }
            }
            for (auto const& token : wrapper_prefix)
            {
                append_part(FormatLaunchToken(token));
            }
            if (!env_vars.empty() || !wrapper_prefix.empty())
            {
                append_part("%command%");
            }
            for (auto const& token : args)
            {
                append_part(FormatLaunchToken(token));
            }
            return preview;
        }
    }

    winrt::fire_and_forget MainWindow::DiscoverGames_Click(IInspectable const&, RoutedEventArgs const&)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running)
        {
            co_return;
        }
        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"GameInstallationDiscoveryRunningStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        std::uint64_t provider_warning_count{};
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto command = MakeCommand(L"discover-games");
            auto const response = m_core->Request(command).GetObject();
            std::vector<GameInstallationRow> discovered;
            std::uint64_t total_installations{};
            auto const raw_total = response.GetNamedValue(L"total_installations", nullptr);
            auto const raw_game_files_modified = response.GetNamedValue(L"game_files_modified", nullptr);
            auto const raw_modded_launch = response.GetNamedValue(L"modded_launch_available", nullptr);
            auto const raw_provider_warnings = response.GetNamedValue(L"provider_warnings", nullptr);
            auto const total_number = raw_total && raw_total.ValueType() == JsonValueType::Number
                ? raw_total.GetNumber() : -1.0;
            auto const valid_total = std::isfinite(total_number) && total_number >= 0.0
                && std::floor(total_number) == total_number
                && total_number < static_cast<double>(std::numeric_limits<std::int64_t>::max());
            if (valid_total)
            {
                total_installations = static_cast<std::uint64_t>(total_number);
            }
            auto const valid_warnings = raw_provider_warnings
                && raw_provider_warnings.ValueType() == JsonValueType::Array
                && raw_provider_warnings.GetArray().Size() <= 128;
            if (valid_warnings)
            {
                provider_warning_count = raw_provider_warnings.GetArray().Size();
            }
            valid_response = ParseGameInstallations(response, discovered)
                && valid_total && total_installations >= discovered.size() && valid_warnings
                && raw_game_files_modified && raw_game_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_game_files_modified.GetBoolean()
                && raw_modded_launch && raw_modded_launch.ValueType() == JsonValueType::Boolean;
            if (!valid_response)
            {
                error_message = L"invalid-response";
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationDiscoveryFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        auto status = Text(L"GameInstallationDiscoveryCompleteStatus");
        if (provider_warning_count > 0)
        {
            status = Text(L"GameInstallationDiscoveryWarningsStatus")
                + L" " + to_hstring(provider_warning_count);
        }
        RefreshGameInstallationsAsync(status);
    }

    void MainWindow::ChooseGameFolder_Click(IInspectable const&, RoutedEventArgs const&)
    {
        if (!m_core || m_game_installation_operation_running)
        {
            return;
        }
        try
        {
            auto const folder = ShowPickFolder(Text(L"GameInstallationPickerTitle"));
            if (folder)
            {
                AddGameInstallationAsync(Utf8(*folder));
            }
        }
        catch (hresult_error const& error)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationAddFailedStatus") + L" " + error.message());
        }
        catch (std::exception const& error)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationAddFailedStatus") + L" " + to_hstring(error.what()));
        }
    }

    winrt::fire_and_forget MainWindow::AddGameInstallationAsync(std::string path)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core || m_game_installation_operation_running || path.empty())
        {
            co_return;
        }
        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"GameInstallationAddRunningStatus"));
        winrt::apartment_context ui_thread;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto command = MakeCommand(L"add-game-installation");
            command.Insert(L"path", JsonValue::CreateStringValue(FromUtf8(path)));
            auto const response = m_core->Request(command).GetObject();
            GameInstallationRow row;
            valid_response = ParseGameInstallation(response, row)
                && row.source == "manual" && row.present && !row.standard_launch_available;
            if (!valid_response)
            {
                error_message = L"invalid-response";
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationAddFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationAddedStatus"));
    }

    winrt::fire_and_forget MainWindow::OpenFolderPathAsync(std::string path)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (path.empty())
        {
            co_return;
        }
        try
        {
            auto const opened = co_await Windows::System::Launcher::LaunchFolderPathAsync(FromUtf8(path));
            if (!opened)
            {
                SetStatus(Text(L"GameDetailsOpenFolderFailedStatus"));
            }
        }
        catch (hresult_error const& error)
        {
            ReportFailure(error);
        }
        catch (std::exception const&)
        {
            SetStatus(Text(L"GameDetailsOpenFolderFailedStatus"));
        }
    }

    winrt::fire_and_forget MainWindow::PopulateGameRuntimeInspectionAsync(
        std::string installation_id,
        StackPanel runtime_container,
        std::shared_ptr<bool> dialog_open_flag)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }

        struct RuntimeInspectionSummary
        {
            bool loaded{};
            hstring error;
            std::optional<std::string> executable_format;
            std::vector<std::string> architectures;
            std::optional<std::string> primary_executable;
            std::string engine;
            std::string runtime;
            std::string execution_environment;
            std::vector<std::string> detected_loaders;
            std::vector<std::string> evidence;
        } runtime_info;

        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"inspect-game-runtime");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(installation_id)));
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            if (auto const inspection = TryGetObject(response, L"inspection"))
            {
                if (auto const fmt = TryGetString(inspection, L"executable_format"))
                {
                    runtime_info.executable_format = Utf8(*fmt);
                }
                if (auto const primary = TryGetString(inspection, L"primary_executable"))
                {
                    runtime_info.primary_executable = Utf8(*primary);
                }
                runtime_info.engine = Utf8(inspection.GetNamedString(L"engine", L"unknown"));
                runtime_info.runtime = Utf8(inspection.GetNamedString(L"runtime", L"unknown"));
                runtime_info.execution_environment = Utf8(inspection.GetNamedString(L"execution_environment", L"unknown"));
                if (auto const archs = TryGetArray(inspection, L"architectures"))
                {
                    for (std::uint32_t i = 0; i < archs->Size(); ++i)
                    {
                        if (archs->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            runtime_info.architectures.emplace_back(Utf8(archs->GetStringAt(i)));
                        }
                    }
                }
                if (auto const loaders = TryGetArray(inspection, L"detected_loaders"))
                {
                    for (std::uint32_t i = 0; i < loaders->Size(); ++i)
                    {
                        if (loaders->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            runtime_info.detected_loaders.emplace_back(Utf8(loaders->GetStringAt(i)));
                        }
                    }
                }
                if (auto const evs = TryGetArray(inspection, L"evidence"))
                {
                    for (std::uint32_t i = 0; i < evs->Size(); ++i)
                    {
                        if (evs->GetAt(i).ValueType() == JsonValueType::String)
                        {
                            runtime_info.evidence.emplace_back(Utf8(evs->GetStringAt(i)));
                        }
                    }
                }
                runtime_info.loaded = true;
            }
        }
        catch (hresult_error const& error)
        {
            runtime_info.error = error.message();
        }
        catch (std::exception const& error)
        {
            runtime_info.error = to_hstring(error.what());
        }

        co_await ui_thread;
        if (!dialog_open_flag || !*dialog_open_flag)
        {
            co_return;
        }

        auto join_list = [](std::vector<std::string> const& items) -> hstring
        {
            std::wstring joined;
            for (std::size_t idx = 0; idx < items.size(); ++idx)
            {
                if (idx != 0) joined += L", ";
                joined += FromUtf8(items[idx]).c_str();
            }
            return hstring(joined);
        };

        auto format_engine = [this](std::string const& engine) -> hstring
        {
            if (engine == "unity-il2cpp") return L"Unity (IL2CPP)";
            if (engine == "unity-mono") return L"Unity (Mono)";
            if (engine == "godot") return L"Godot";
            if (engine == "unreal") return L"Unreal Engine";
            if (engine == "unknown" || engine.empty()) return Text(L"GameRuntimeUnknownValue");
            return FromUtf8(engine);
        };

        auto format_environment = [this](std::string const& env) -> hstring
        {
            if (env == "native") return Text(L"GameRuntimeEnvNative");
            if (env == "steam-proton") return Text(L"GameRuntimeEnvProton");
            if (env == "macos-rosetta") return Text(L"GameRuntimeEnvRosetta");
            if (env == "unknown" || env.empty()) return Text(L"GameRuntimeUnknownValue");
            return FromUtf8(env);
        };

        runtime_container.Children().Clear();
        TextBlock runtime_body;
        runtime_body.TextWrapping(TextWrapping::Wrap);
        runtime_body.IsTextSelectionEnabled(true);
        if (runtime_info.loaded)
        {
            auto arch_display = runtime_info.architectures.empty()
                ? Text(L"GameRuntimeNoneDetected")
                : join_list(runtime_info.architectures);
            if (runtime_info.executable_format && !runtime_info.executable_format->empty())
            {
                arch_display = FromUtf8(*runtime_info.executable_format) + L" (" + arch_display + L")";
            }
            auto loaders_display = runtime_info.detected_loaders.empty()
                ? Text(L"GameRuntimeNoneDetected")
                : join_list(runtime_info.detected_loaders);
            auto runtime_display = (runtime_info.runtime.empty() || runtime_info.runtime == "unknown")
                ? Text(L"GameRuntimeUnknownValue")
                : FromUtf8(runtime_info.runtime);

            hstring runtime_text =
                Text(L"GameRuntimeEngineLabel") + L": " + format_engine(runtime_info.engine) + L"\n"
                + Text(L"GameRuntimeRuntimeLabel") + L": " + runtime_display + L"\n"
                + Text(L"GameRuntimeArchitectureLabel") + L": " + arch_display + L"\n"
                + Text(L"GameRuntimeEnvironmentLabel") + L": " + format_environment(runtime_info.execution_environment) + L"\n"
                + Text(L"GameRuntimeLoadersLabel") + L": " + loaders_display;
            if (runtime_info.primary_executable && !runtime_info.primary_executable->empty())
            {
                runtime_text = runtime_text + L"\n" + Text(L"GameRuntimePrimaryExeLabel") + L": "
                    + FromUtf8(*runtime_info.primary_executable);
            }
            if (!runtime_info.evidence.empty())
            {
                runtime_text = runtime_text + L"\n" + Text(L"GameRuntimeEvidenceLabel") + L":";
                for (auto const& ev : runtime_info.evidence)
                {
                    runtime_text = runtime_text + L"\n• " + FromUtf8(ev);
                }
            }
            runtime_body.Text(runtime_text);
        }
        else if (!runtime_info.error.empty())
        {
            runtime_body.Text(Text(L"GameRuntimeInspectFailedStatus") + L" " + runtime_info.error);
        }
        else
        {
            runtime_body.Text(Text(L"GameRuntimeUnavailableStatus"));
        }
        runtime_container.Children().Append(runtime_body);
    }

    winrt::fire_and_forget MainWindow::ShowGameInstallationDetailsAsync(std::string installation_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const found = FindGameInstallation(installation_id);
        if (!found)
        {
            co_return;
        }
        auto const row = *found;

        auto const source = row.source == "steam" ? Text(L"GameInstallationSourceSteam")
            : row.source == "heroic-epic" ? Text(L"GameInstallationSourceHeroicEpic")
            : row.source == "heroic-gog" ? Text(L"GameInstallationSourceHeroicGog")
            : row.source == "epic-launcher" ? Text(L"GameInstallationSourceEpicLauncher")
            : row.source == "manual" ? Text(L"GameInstallationSourceManual")
            : Text(L"GameInstallationSourceProvider");
        auto const presence = row.present ? Text(L"GameInstallationPresent") : Text(L"GameInstallationMissing");
        auto const active = row.selected ? Text(L"GameInstallationActive") : Text(L"GameInstallationInactive");
        auto const build = row.provider_build_id
            ? Text(row.source == "steam" ? L"GameInstallationBuildPrefix" : L"GameInstallationVersionPrefix") + L": " + FromUtf8(*row.provider_build_id)
            : Text(L"GameInstallationBuildUnknown");
        auto const identity = row.identity_status == "provider-reported"
            ? Text(L"GameInstallationIdentityProviderReported")
            : row.identity_status == "game-validated" ? Text(L"GameInstallationIdentityGameValidated")
            : Text(L"GameInstallationIdentityUnidentified");
        auto const compatibility = row.compatibility_status == "runtime-verified"
            ? Text(L"ModdedLaunchAvailable")
            : row.compatibility_status == "unsupported"
                ? Text(L"GameInstallationModdedLaunchUnavailable")
                : Text(L"GameInstallationCompatibilityNotVerified");
        auto const standard_launch = !row.present
            ? Text(L"GameInstallationStandardLaunchUnavailable")
            : row.standard_launch_available
                ? Text(L"GameInstallationStandardLaunchAvailable")
                : row.standard_launch_unavailable_reason == "multiple-steam-installations"
                    ? Text(L"GameInstallationStandardLaunchAmbiguous")
                    : row.standard_launch_unavailable_reason == "launcher-route-unavailable"
                        ? Text(L"GameInstallationStandardLaunchRouteUnavailable")
                        : Text(L"GameInstallationStandardLaunchUnavailable");

        hstring evidence_text;
        for (auto const& evidence : row.identity_evidence)
        {
            auto const label = evidence == "provider-product-id" ? Text(L"GameEvidenceProviderProductId")
                : evidence == "provider-display-name" ? Text(L"GameEvidenceProviderDisplayName")
                : evidence == "user-selected-folder" ? Text(L"GameEvidenceUserSelectedFolder")
                : evidence == "game-adapter-match" ? Text(L"GameEvidenceGameAdapterMatch")
                : FromUtf8(evidence);
            if (!evidence_text.empty()) evidence_text = evidence_text + L" · ";
            evidence_text = evidence_text + label;
        }

        auto const section_header_style = LookupStyle(L"WaypointSectionHeaderStyle");
        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");

        StackPanel content_stack;
        content_stack.Spacing(10);

        TextBlock runtime_heading;
        runtime_heading.Text(Text(L"GameRuntimeSectionHeading"));
        if (section_header_style) runtime_heading.Style(section_header_style);
        content_stack.Children().Append(runtime_heading);

        StackPanel runtime_container;
        runtime_container.Spacing(6);
        auto dialog_open_flag = std::make_shared<bool>(true);
        if (m_core && row.present)
        {
            StackPanel loading_row;
            loading_row.Orientation(Orientation::Horizontal);
            loading_row.Spacing(8);
            ProgressRing ring;
            ring.IsActive(true);
            ring.Width(18.0);
            ring.Height(18.0);
            TextBlock loading_label;
            loading_label.Text(Text(L"GameRuntimeInspectingStatus"));
            if (secondary_style) loading_label.Style(secondary_style);
            loading_label.VerticalAlignment(VerticalAlignment::Center);
            loading_row.Children().Append(ring);
            loading_row.Children().Append(loading_label);
            runtime_container.Children().Append(loading_row);
            PopulateGameRuntimeInspectionAsync(row.id, runtime_container, dialog_open_flag);
        }
        else
        {
            TextBlock unavailable;
            unavailable.Text(Text(L"GameRuntimeUnavailableStatus"));
            unavailable.TextWrapping(TextWrapping::Wrap);
            runtime_container.Children().Append(unavailable);
        }
        content_stack.Children().Append(runtime_container);

        TextBlock install_heading;
        install_heading.Text(Text(L"GameDetailsInstallSectionHeading"));
        if (section_header_style) install_heading.Style(section_header_style);
        content_stack.Children().Append(install_heading);

        hstring details = source + L" · " + build + L" · " + presence + L" · " + active + L"\n"
            + identity;
        if (row.provider_product_id)
        {
            details = details + L"\n" + Text(L"GameInstallationProductIdPrefix") + L": " + FromUtf8(*row.provider_product_id);
        }
        details = details + L"\n" + Text(L"GameInstallationIdentityEvidence") + L": " + evidence_text
            + L"\n" + standard_launch + L"\n" + compatibility;

        TextBlock install_body;
        install_body.Text(details);
        install_body.TextWrapping(TextWrapping::Wrap);
        install_body.IsTextSelectionEnabled(true);
        content_stack.Children().Append(install_body);

        TextBlock path_heading;
        path_heading.Text(Text(L"GameDetailsPathLabel"));
        if (secondary_style) path_heading.Style(secondary_style);
        content_stack.Children().Append(path_heading);

        TextBlock path_body;
        path_body.Text(FromUtf8(row.path));
        path_body.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
        path_body.TextWrapping(TextWrapping::Wrap);
        path_body.IsTextSelectionEnabled(true);
        content_stack.Children().Append(path_body);

        ScrollViewer scroll;
        scroll.Content(content_stack);
        scroll.MaxHeight(460);

        ContentDialog dialog;
        dialog.Title(winrt::box_value(FromUtf8(row.display_name) + L" — " + Text(L"GameInstallationDetails")));
        dialog.Content(scroll);
        if (row.present)
        {
            dialog.PrimaryButtonText(Text(L"GameDetailsOpenFolderAction"));
        }
        dialog.CloseButtonText(Text(L"CloseButton"));
        dialog.DefaultButton(ContentDialogButton::Close);
        auto const decision = co_await ShowDialogSafelyAsync(dialog);
        *dialog_open_flag = false;
        if (decision == ContentDialogResult::Primary && row.present)
        {
            OpenFolderPathAsync(row.path);
        }
    }

    winrt::fire_and_forget MainWindow::ShowGameLaunchOptionsDialogAsync(std::string installation_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const found = FindGameInstallation(installation_id);
        if (!m_core || !found || m_game_installation_operation_running)
        {
            co_return;
        }
        auto const row = *found;

        winrt::apartment_context ui_thread;
        auto plan_cmd = MakeCommand(L"get-launch-plan");
        plan_cmd.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(row.id)));

        std::string custom_args = row.launch_custom_args;
        std::string proton_dll = row.launch_proton_dll_override.value_or(std::string{});
        std::string suggested_dll;
        std::string steam_preview;
        bool proton_detected{};
        std::vector<std::string> notes;
        hstring plan_error;

        SetGameInstallationBusy(true);
        co_await winrt::resume_background();
        try
        {
            auto const plan = m_core->Request(plan_cmd).GetObject();
            if (auto const opts = TryGetObject(plan, L"launch_options"))
            {
                if (auto const args = TryGetString(opts, L"custom_args"))
                {
                    custom_args = Utf8(*args);
                }
                if (auto const dll = TryGetString(opts, L"proton_dll_override"))
                {
                    proton_dll = Utf8(*dll);
                }
            }
            if (auto const suggested = TryGetString(plan, L"suggested_dll_override"))
            {
                suggested_dll = Utf8(*suggested);
            }
            if (auto const preview = TryGetString(plan, L"steam_launch_options_preview"))
            {
                steam_preview = Utf8(*preview);
            }
            proton_detected = plan.GetNamedBoolean(L"proton_detected", false);
            if (auto const note_arr = TryGetArray(plan, L"notes"))
            {
                for (std::uint32_t i = 0; i < note_arr->Size(); ++i)
                {
                    if (note_arr->GetAt(i).ValueType() == JsonValueType::String)
                    {
                        notes.emplace_back(Utf8(note_arr->GetStringAt(i)));
                    }
                }
            }
        }
        catch (hresult_error const& error)
        {
            plan_error = error.message();
        }
        catch (std::exception const& error)
        {
            plan_error = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!plan_error.empty())
        {
            SetStatus(Text(L"OperationFailedPrefix") + L" " + plan_error);
            co_return;
        }
        if (!m_core || !FindGameInstallation(row.id))
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }

        auto const secondary_style = LookupStyle(L"WaypointSecondaryTextStyle");

        StackPanel stack;
        stack.Spacing(10);

        TextBox custom_args_box;
        custom_args_box.Header(winrt::box_value(Text(L"LaunchOptionsCustomArgsLabel")));
        custom_args_box.PlaceholderText(Text(L"LaunchOptionsCustomArgsPlaceholder"));
        custom_args_box.Text(FromUtf8(custom_args));
        AutomationProperties::SetName(custom_args_box, Text(L"LaunchOptionsCustomArgsLabel"));
        stack.Children().Append(custom_args_box);

        TextBox dll_override_box;
        dll_override_box.Header(winrt::box_value(Text(L"LaunchOptionsProtonDllLabel")));
        dll_override_box.PlaceholderText(!suggested_dll.empty()
            ? FromUtf8(suggested_dll)
            : Text(L"LaunchOptionsProtonDllPlaceholder"));
        dll_override_box.Text(FromUtf8(proton_dll));
        AutomationProperties::SetName(dll_override_box, Text(L"LaunchOptionsProtonDllLabel"));
        stack.Children().Append(dll_override_box);

        if (proton_detected || !suggested_dll.empty())
        {
            TextBlock proton_hint;
            proton_hint.Text(!suggested_dll.empty()
                ? Text(L"LaunchOptionsSuggestedDllPrefix") + L" " + FromUtf8(suggested_dll)
                : Text(L"LaunchOptionsProtonDetectedNotice"));
            if (secondary_style) proton_hint.Style(secondary_style);
            stack.Children().Append(proton_hint);
        }

        TextBlock preview_label;
        preview_label.Text(Text(L"LaunchOptionsSteamPreviewLabel"));
        preview_label.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
        stack.Children().Append(preview_label);

        Grid preview_row;
        preview_row.ColumnSpacing(8);
        ColumnDefinition text_col;
        text_col.Width(GridLengthHelper::FromValueAndType(1.0, GridUnitType::Star));
        ColumnDefinition copy_col;
        copy_col.Width(GridLengthHelper::Auto());
        preview_row.ColumnDefinitions().Append(text_col);
        preview_row.ColumnDefinitions().Append(copy_col);

        TextBox preview_box;
        preview_box.Text(FromUtf8(steam_preview));
        preview_box.PlaceholderText(Text(L"LaunchOptionsSteamPreviewPlaceholder"));
        preview_box.IsReadOnly(true);
        preview_box.TextWrapping(TextWrapping::Wrap);
        preview_box.FontFamily(winrt::Microsoft::UI::Xaml::Media::FontFamily(L"Consolas"));
        AutomationProperties::SetName(preview_box, Text(L"LaunchOptionsSteamPreviewLabel"));
        Grid::SetColumn(preview_box, 0);
        preview_row.Children().Append(preview_box);

        Button copy_button;
        copy_button.Content(winrt::box_value(Text(L"CopyButton")));
        copy_button.VerticalAlignment(VerticalAlignment::Center);
        copy_button.IsEnabled(!steam_preview.empty());
        copy_button.Click([weak = get_weak(), weak_preview = winrt::make_weak(preview_box)](IInspectable const&, RoutedEventArgs const&)
        {
            auto const box = weak_preview.get();
            if (!box)
            {
                return;
            }
            auto const current_preview = box.Text();
            if (current_preview.empty())
            {
                return;
            }
            winrt::Windows::ApplicationModel::DataTransfer::DataPackage package;
            package.SetText(current_preview);
            winrt::Windows::ApplicationModel::DataTransfer::Clipboard::SetContent(package);
            winrt::Windows::ApplicationModel::DataTransfer::Clipboard::Flush();
            if (auto self = weak.get())
            {
                self->SetStatus(self->Text(L"LaunchOptionsSteamPreviewCopiedStatus"));
            }
        });
        Grid::SetColumn(copy_button, 1);
        preview_row.Children().Append(copy_button);
        stack.Children().Append(preview_row);

        auto on_launch_input_changed = [
            weak_args = winrt::make_weak(custom_args_box),
            weak_dll = winrt::make_weak(dll_override_box),
            weak_preview = winrt::make_weak(preview_box),
            weak_copy = winrt::make_weak(copy_button),
            initial_args = custom_args,
            initial_dll = proton_dll,
            initial_preview = steam_preview,
            suggested_dll,
            proton_detected
        ](IInspectable const&, TextChangedEventArgs const&)
        {
            auto const args_control = weak_args.get();
            auto const dll_control = weak_dll.get();
            auto const preview_control = weak_preview.get();
            auto const copy_control = weak_copy.get();
            if (!args_control || !dll_control || !preview_control || !copy_control)
            {
                return;
            }
            try
            {
                auto const current_args = Utf8(args_control.Text());
                auto const current_dll = Utf8(dll_control.Text());
                std::string updated_preview;
                if (current_args == initial_args
                    && TrimAsciiWhitespace(current_dll) == TrimAsciiWhitespace(initial_dll)
                    && !initial_preview.empty())
                {
                    updated_preview = initial_preview;
                }
                else
                {
                    updated_preview = FormatLiveSteamLaunchOptionsPreview(
                        current_args, current_dll, suggested_dll, proton_detected);
                }
                preview_control.Text(FromUtf8(updated_preview));
                copy_control.IsEnabled(!updated_preview.empty());
            }
            catch (...)
            {
                // Keep previous preview if transient input cannot be UTF-8 encoded.
            }
        };
        custom_args_box.TextChanged(on_launch_input_changed);
        dll_override_box.TextChanged(on_launch_input_changed);

        if (!notes.empty())
        {
            std::wstring joined_notes;
            for (std::size_t idx = 0; idx < notes.size(); ++idx)
            {
                if (idx != 0) joined_notes += L"\n";
                joined_notes += L"• ";
                joined_notes += FromUtf8(notes[idx]).c_str();
            }
            TextBlock notes_text;
            notes_text.Text(hstring(joined_notes));
            if (secondary_style) notes_text.Style(secondary_style);
            stack.Children().Append(notes_text);
        }

        ScrollViewer scroll;
        scroll.Content(stack);
        scroll.MaxHeight(420);

        ContentDialog dialog;
        dialog.Title(winrt::box_value(FromUtf8(row.display_name) + L" — " + Text(L"LaunchOptionsDialogTitle")));
        dialog.Content(scroll);
        dialog.PrimaryButtonText(Text(L"SaveButton"));
        dialog.CloseButtonText(Text(L"CancelButton"));
        dialog.DefaultButton(ContentDialogButton::Primary);
        if (co_await ShowDialogSafelyAsync(dialog) != ContentDialogResult::Primary)
        {
            co_return;
        }
        if (!m_core || m_game_installation_operation_running || !FindGameInstallation(row.id))
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }

        auto const entered_args = custom_args_box.Text();
        auto const entered_dll = dll_override_box.Text();
        auto save_cmd = MakeCommand(L"set-installation-launch-options");
        save_cmd.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(row.id)));
        save_cmd.Insert(L"custom_args", JsonValue::CreateStringValue(entered_args));
        if (entered_dll.empty())
        {
            save_cmd.Insert(L"proton_dll_override", JsonValue::CreateNullValue());
        }
        else
        {
            save_cmd.Insert(L"proton_dll_override", JsonValue::CreateStringValue(entered_dll));
        }

        SetGameInstallationBusy(true);
        hstring save_error;
        co_await winrt::resume_background();
        try
        {
            (void)m_core->Request(save_cmd);
        }
        catch (hresult_error const& error)
        {
            save_error = error.message();
        }
        catch (std::exception const& error)
        {
            save_error = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!save_error.empty())
        {
            SetStatus(Text(L"OperationFailedPrefix") + L" " + save_error);
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"LaunchOptionsSavedStatus"), false);
    }

    winrt::fire_and_forget MainWindow::SelectGameInstallationByIdAsync(std::string installation_id, bool open_mods)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = FindGameInstallation(installation_id);
        if (!m_core || m_game_installation_operation_running || !selected || !selected->present)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }
        if (selected->selected)
        {
            if (open_mods)
            {
                RequestNavigationToPage(L"mods");
            }
            co_return;
        }
        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"select-game-installation");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
        hstring error_message;
        bool valid_response{};
        auto const selected_id = selected->id;
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_id = response.GetNamedValue(L"installation_id", nullptr);
            auto const raw_selected = response.GetNamedValue(L"selected", nullptr);
            valid_response = raw_id && raw_id.ValueType() == JsonValueType::String
                && Utf8(raw_id.GetString()) == selected_id
                && raw_selected && raw_selected.ValueType() == JsonValueType::Boolean
                && raw_selected.GetBoolean();
            if (!valid_response)
            {
                error_message = L"invalid-response";
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationSelectFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationSelectedStatus"), open_mods);
    }

    winrt::fire_and_forget MainWindow::RemoveGameInstallationByIdAsync(std::string installation_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = FindGameInstallation(installation_id);
        if (!m_core || m_game_installation_operation_running || !selected)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }
        ContentDialog confirmation;
        confirmation.Title(winrt::box_value(Text(L"GameInstallationRemoveConfirmTitle")));
        confirmation.Content(winrt::box_value(Text(L"GameInstallationRemoveConfirmDescription") + L"\n\n"
            + FromUtf8(selected->display_name) + L"\n" + FromUtf8(selected->path)));
        confirmation.PrimaryButtonText(Text(L"GameInstallationRemoveConfirmAction"));
        confirmation.CloseButtonText(Text(L"CancelButton"));
        confirmation.DefaultButton(ContentDialogButton::Close);
        auto const decision = co_await ShowDialogSafelyAsync(confirmation);
        if (decision != ContentDialogResult::Primary)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationRemoveCancelledStatus"));
            co_return;
        }
        if (!m_core || m_game_installation_operation_running || !FindGameInstallation(selected->id))
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationSelectRequiredStatus"));
            co_return;
        }

        SetGameInstallationBusy(true);
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"remove-game-installation");
        command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(selected->id)));
        command.Insert(L"confirmed", JsonValue::CreateBooleanValue(true));
        auto const selected_id = selected->id;
        hstring error_message;
        bool valid_response{};
        co_await winrt::resume_background();
        try
        {
            auto const response = m_core->Request(command).GetObject();
            auto const raw_id = response.GetNamedValue(L"installation_id", nullptr);
            auto const raw_removed = response.GetNamedValue(L"removed", nullptr);
            auto const raw_files_modified = response.GetNamedValue(L"game_files_modified", nullptr);
            valid_response = raw_id && raw_id.ValueType() == JsonValueType::String
                && Utf8(raw_id.GetString()) == selected_id
                && raw_removed && raw_removed.ValueType() == JsonValueType::Boolean && raw_removed.GetBoolean()
                && raw_files_modified && raw_files_modified.ValueType() == JsonValueType::Boolean
                && !raw_files_modified.GetBoolean();
            if (!valid_response)
            {
                error_message = L"invalid-response";
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        if (!error_message.empty())
        {
            GameInstallationsStatusText().Text(error_message == L"invalid-response"
                ? Text(L"GameInstallationInvalidResponseStatus")
                : Text(L"GameInstallationRemoveFailedStatus") + L" " + error_message);
            co_return;
        }
        if (!valid_response)
        {
            GameInstallationsStatusText().Text(Text(L"GameInstallationInvalidResponseStatus"));
            co_return;
        }
        RefreshGameInstallationsAsync(Text(L"GameInstallationRemovedStatus"));
    }

    winrt::fire_and_forget MainWindow::LaunchStandardGameByIdAsync(std::string installation_id)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        auto const selected = FindGameInstallation(installation_id);
        if (!m_core || m_game_installation_operation_running || !selected || !selected->present
            || !selected->standard_launch_available || !selected->provider_product_id)
        {
            GameInstallationsStatusText().Text(Text(L"StandardLaunchUnavailableStatus"));
            co_return;
        }

        SetGameInstallationBusy(true);
        GameInstallationsStatusText().Text(Text(L"StandardLaunchStartingStatus"));
        winrt::apartment_context ui_thread;
        auto const needs_select = !selected->selected;
        auto const target_id = selected->id;
        auto const provider_product_id = *selected->provider_product_id;
        auto const expected_uri = std::string("steam://rungameid/") + provider_product_id;
        auto select_command = MakeCommand(L"select-game-installation");
        select_command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(target_id)));
        auto launch_command = MakeCommand(L"get-standard-launch-uri");
        launch_command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(target_id)));

        hstring error_message;
        std::string uri;
        bool invalid_response{};
        bool select_failed{};
        bool auto_selected{};
        bool launch_attempted{};
        bool handed_off{};
        bool record_failed{};

        co_await winrt::resume_background();
        try
        {
            if (needs_select)
            {
                auto const select_response = m_core->Request(select_command).GetObject();
                auto const raw_id = select_response.GetNamedValue(L"installation_id", nullptr);
                auto const raw_selected = select_response.GetNamedValue(L"selected", nullptr);
                auto const select_valid = raw_id && raw_id.ValueType() == JsonValueType::String
                    && Utf8(raw_id.GetString()) == target_id
                    && raw_selected && raw_selected.ValueType() == JsonValueType::Boolean
                    && raw_selected.GetBoolean();
                if (!select_valid)
                {
                    invalid_response = true;
                    select_failed = true;
                }
                else
                {
                    auto_selected = true;
                }
            }

            if (!select_failed)
            {
                auto const response = m_core->Request(launch_command).GetObject();
                auto const raw_uri = response.GetNamedValue(L"uri", nullptr);
                auto const raw_provider_product_id = response.GetNamedValue(L"provider_product_id", nullptr);
                auto const raw_handoff_only = response.GetNamedValue(L"handoff_only", nullptr);
                auto const raw_process_tracked = response.GetNamedValue(L"game_process_tracked", nullptr);
                auto const raw_modded_launch = response.GetNamedValue(L"modded_launch_available", nullptr);
                bool const valid_response = raw_uri && raw_uri.ValueType() == JsonValueType::String
                    && Utf8(raw_uri.GetString()) == expected_uri
                    && raw_provider_product_id && raw_provider_product_id.ValueType() == JsonValueType::String
                    && Utf8(raw_provider_product_id.GetString()) == provider_product_id
                    && raw_handoff_only && raw_handoff_only.ValueType() == JsonValueType::Boolean
                    && raw_handoff_only.GetBoolean()
                    && raw_process_tracked && raw_process_tracked.ValueType() == JsonValueType::Boolean
                    && !raw_process_tracked.GetBoolean()
                    && raw_modded_launch && raw_modded_launch.ValueType() == JsonValueType::Boolean;
                if (!valid_response)
                {
                    invalid_response = true;
                }
                else
                {
                    uri = Utf8(raw_uri.GetString());
                }
            }
        }
        catch (hresult_error const& error)
        {
            error_message = error.message();
        }
        catch (std::exception const& error)
        {
            error_message = to_hstring(error.what());
        }

        if (!uri.empty())
        {
            co_await ui_thread;
            launch_attempted = true;
            try
            {
                handed_off = co_await Windows::System::Launcher::LaunchUriAsync(Uri(FromUtf8(uri)));
            }
            catch (hresult_error const& error)
            {
                error_message = error.message();
            }
            catch (std::exception const& error)
            {
                error_message = to_hstring(error.what());
            }
        }

        if (launch_attempted)
        {
            co_await winrt::resume_background();
            try
            {
                auto record_command = MakeCommand(L"record-standard-launch-handoff");
                record_command.Insert(L"installation_id", JsonValue::CreateStringValue(FromUtf8(target_id)));
                record_command.Insert(L"handed_off", JsonValue::CreateBooleanValue(handed_off));
                auto const record = m_core->Request(record_command).GetObject();
                auto const raw_recorded = record.GetNamedValue(L"recorded", nullptr);
                record_failed = !raw_recorded || raw_recorded.ValueType() != JsonValueType::Boolean
                    || !raw_recorded.GetBoolean();
            }
            catch (...)
            {
                record_failed = true;
            }
        }

        co_await ui_thread;
        SetGameInstallationBusy(false);
        hstring status;
        if (invalid_response)
        {
            status = Text(L"GameInstallationInvalidResponseStatus");
        }
        else if (!uri.empty() && handed_off)
        {
            status = Text(L"StandardLaunchHandoffSuccessStatus");
            if (record_failed)
            {
                status = status + L" " + Text(L"StandardLaunchRecordFailedSuffix");
            }
        }
        else
        {
            status = uri.empty()
                ? Text(L"StandardLaunchPrepareFailedStatus")
                : Text(L"StandardLaunchHandoffFailedStatus");
            if (!error_message.empty())
            {
                status = status + L" " + error_message;
            }
            if (record_failed)
            {
                status = status + L" " + Text(L"StandardLaunchRecordFailedSuffix");
            }
        }
        GameInstallationsStatusText().Text(status);
        if (auto_selected)
        {
            RefreshGameInstallationsAsync(status, false);
        }
    }
}
