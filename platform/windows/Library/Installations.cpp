#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshLibrary()
    {
        if (!m_core)
        {
            return;
        }
        RefreshLibraryAsync();
        RefreshGameInstallations();
    }

    winrt::fire_and_forget MainWindow::RefreshLibraryAsync()
    {
        [[maybe_unused]] auto lifetime = get_strong();
        if (!m_core)
        {
            co_return;
        }
        winrt::apartment_context ui_thread;
        hstring app_version;
        hstring error_message;
        co_await winrt::resume_background();
        try
        {
            auto const overview = m_core->Request(MakeCommand(L"get-overview")).GetObject();
            app_version = overview.GetNamedString(L"app_version", L"");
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
        if (!error_message.empty())
        {
            SetStatus(Text(L"OperationFailedPrefix") + L" " + error_message);
            co_return;
        }
        if (!app_version.empty())
        {
            SetStatus(Text(L"AppVersionPrefix") + L" " + app_version);
        }
    }

    bool MainWindow::ParseGameInstallation(JsonObject const& value, GameInstallationRow& row) const
    {
        auto const id = TryGetString(value, L"id");
        auto const raw_game_id = value.GetNamedValue(L"game_id", nullptr);
        auto const display_name = TryGetString(value, L"display_name");
        auto const path = TryGetString(value, L"path");
        auto const source = TryGetString(value, L"source");
        auto const identity_status = TryGetString(value, L"identity_status");
        auto const compatibility_status = TryGetString(value, L"compatibility_status");
        auto const raw_product_id = value.GetNamedValue(L"provider_product_id", nullptr);
        auto const raw_build_id = value.GetNamedValue(L"provider_build_id", nullptr);
        auto const evidence = TryGetArray(value, L"identity_evidence");
        auto const raw_selected = value.GetNamedValue(L"is_selected", nullptr);
        auto const raw_present = value.GetNamedValue(L"present", nullptr);
        auto const raw_standard_launch = value.GetNamedValue(L"standard_launch_available", nullptr);
        auto const raw_launch_reason = value.GetNamedValue(L"standard_launch_unavailable_reason", nullptr);
        auto const raw_modded_launch = value.GetNamedValue(L"modded_launch_available", nullptr);
        if (!id || id->empty() || !raw_game_id
            || !display_name || display_name->empty()
            || !path || path->empty() || !std::filesystem::path(std::wstring(path->c_str())).is_absolute()
            || !source
            || !identity_status
            || (Utf8(*identity_status) != "provider-reported" && Utf8(*identity_status) != "game-validated"
                && Utf8(*identity_status) != "unidentified")
            || !compatibility_status
            || (Utf8(*compatibility_status) != "unsupported" && Utf8(*compatibility_status) != "runtime-verified")
            || !evidence || evidence->Size() == 0
            || !raw_selected || raw_selected.ValueType() != JsonValueType::Boolean
            || !raw_present || raw_present.ValueType() != JsonValueType::Boolean
            || !raw_standard_launch || raw_standard_launch.ValueType() != JsonValueType::Boolean
            || !raw_launch_reason
            || !raw_modded_launch || raw_modded_launch.ValueType() != JsonValueType::Boolean)
        {
            return false;
        }

        std::vector<std::string> identity_evidence;
        std::set<std::string> unique_evidence;
        for (std::uint32_t index = 0; index < evidence->Size(); ++index)
        {
            if (evidence->GetAt(index).ValueType() != JsonValueType::String)
            {
                return false;
            }
            auto const item = Utf8(evidence->GetAt(index).GetString());
            if (item.empty() || !unique_evidence.emplace(item).second)
            {
                return false;
            }
            if (item != "provider-product-id" && item != "provider-display-name"
                && item != "user-selected-folder" && item != "game-adapter-match")
            {
                return false;
            }
            identity_evidence.push_back(item);
        }

        std::string launch_unavailable_reason;
        if (raw_launch_reason.ValueType() == JsonValueType::String)
        {
            launch_unavailable_reason = Utf8(raw_launch_reason.GetString());
        }
        else if (raw_launch_reason.ValueType() != JsonValueType::Null)
        {
            return false;
        }

        std::optional<std::string> game_id;
        if (raw_game_id.ValueType() == JsonValueType::String)
        {
            auto const candidate_game_id = Utf8(raw_game_id.GetString());
            auto const valid_game_id = !candidate_game_id.empty() && candidate_game_id.size() <= 80
                && ((candidate_game_id.front() >= 'a' && candidate_game_id.front() <= 'z')
                    || (candidate_game_id.front() >= '0' && candidate_game_id.front() <= '9'))
                && std::all_of(candidate_game_id.begin(), candidate_game_id.end(), [](unsigned char character) {
                    return (character >= 'a' && character <= 'z') || (character >= '0' && character <= '9')
                        || character == '-' || character == '_' || character == '.';
                });
            if (!valid_game_id)
            {
                return false;
            }
            game_id = candidate_game_id;
        }
        else if (raw_game_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }

        std::optional<std::string> provider_product_id;
        if (raw_product_id && raw_product_id.ValueType() == JsonValueType::String)
        {
            auto const product_id = Utf8(raw_product_id.GetString());
            if (product_id.empty() || product_id.size() > 256
                || !std::all_of(product_id.begin(), product_id.end(), [](unsigned char character) {
                    return std::isalnum(character) || character == '-' || character == '_' || character == '.';
                }))
            {
                return false;
            }
            provider_product_id = product_id;
        }
        else if (!raw_product_id || raw_product_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }
        auto const source_text = Utf8(*source);
        auto const identity_status_text = Utf8(*identity_status);
        auto const valid_source_id = !source_text.empty() && source_text.size() <= 64
            && ((source_text.front() >= 'a' && source_text.front() <= 'z')
                || (source_text.front() >= '0' && source_text.front() <= '9'))
            && std::all_of(source_text.begin(), source_text.end(), [](unsigned char character) {
                return (character >= 'a' && character <= 'z') || (character >= '0' && character <= '9')
                    || character == '-' || character == '_' || character == '.';
            });
        auto const present = raw_present.GetBoolean();
        auto const standard_launch_available = raw_standard_launch.GetBoolean();
        bool const numeric_product_id = provider_product_id.has_value()
            && std::all_of(provider_product_id->begin(), provider_product_id->end(), [](unsigned char character) {
                return std::isdigit(character);
            });
        std::set<std::string> const provider_evidence{ "provider-product-id", "provider-display-name" };
        std::set<std::string> const manual_evidence{ "user-selected-folder" };
        auto const valid_source_product_id = source_text == "manual"
            ? (identity_status_text == "unidentified" && !game_id && !provider_product_id
                    && unique_evidence == manual_evidence)
                || (identity_status_text == "game-validated" && game_id && !provider_product_id
                    && unique_evidence == std::set<std::string>{ "user-selected-folder", "game-adapter-match" })
            : (identity_status_text == "provider-reported" && !game_id && provider_product_id
                    && (source_text != "steam" || numeric_product_id) && unique_evidence == provider_evidence)
                || (identity_status_text == "game-validated" && game_id && provider_product_id
                    && (source_text != "steam" || numeric_product_id)
                    && unique_evidence == std::set<std::string>{ "provider-product-id", "provider-display-name", "game-adapter-match" });
        auto const valid_launch_reason = launch_unavailable_reason.empty()
            || launch_unavailable_reason == "installation-missing"
            || launch_unavailable_reason == "launcher-route-unavailable"
            || launch_unavailable_reason == "multiple-steam-installations";
        if (!valid_source_id || !valid_source_product_id || !valid_launch_reason
            || standard_launch_available != launch_unavailable_reason.empty()
            || (!present && launch_unavailable_reason != "installation-missing")
            || (present && source_text != "steam" && launch_unavailable_reason != "launcher-route-unavailable")
            || (present && source_text == "steam" && !standard_launch_available
                && launch_unavailable_reason != "multiple-steam-installations")
            || (standard_launch_available && (!present || source_text != "steam"))
            || (raw_selected.GetBoolean() && !present))
        {
            return false;
        }

        std::optional<std::string> provider_build_id;
        if (raw_build_id && raw_build_id.ValueType() == JsonValueType::String)
        {
            auto const raw_build_text = raw_build_id.GetString();
            auto const build_id = Utf8(raw_build_text);
            if (build_id.empty() || build_id.size() > 256
                || std::any_of(raw_build_text.begin(), raw_build_text.end(), [](wchar_t character) {
                    return std::iswcntrl(character) != 0;
                }))
            {
                return false;
            }
            provider_build_id = build_id;
        }
        else if (!raw_build_id || raw_build_id.ValueType() != JsonValueType::Null)
        {
            return false;
        }
        if (provider_build_id && source_text == "manual")
        {
            return false;
        }
        if (standard_launch_available && !provider_product_id)
        {
            return false;
        }

        std::string launch_custom_args;
        std::optional<std::string> launch_proton_dll_override;
        if (auto const launch_opts = TryGetObject(value, L"launch_options"))
        {
            if (auto const custom = TryGetString(launch_opts, L"custom_args"))
            {
                launch_custom_args = Utf8(*custom);
            }
            if (auto const dll = TryGetString(launch_opts, L"proton_dll_override"); dll && !dll->empty())
            {
                launch_proton_dll_override = Utf8(*dll);
            }
        }

        row = GameInstallationRow{
            Utf8(*id),
            std::move(game_id),
            Utf8(*display_name),
            Utf8(*path),
            source_text,
            provider_product_id,
            std::move(provider_build_id),
            identity_status_text,
            Utf8(*compatibility_status),
            raw_selected.GetBoolean(),
            present,
            standard_launch_available,
            raw_modded_launch.GetBoolean(),
            std::move(launch_unavailable_reason),
            std::move(identity_evidence),
            std::move(launch_custom_args),
            std::move(launch_proton_dll_override)
        };
        return true;
    }

    bool MainWindow::ParseGameInstallations(
        JsonObject const& response,
        std::vector<GameInstallationRow>& rows) const
    {
        auto const values = TryGetArray(response, L"installations");
        if (!values)
        {
            return false;
        }
        std::set<std::string> ids;
        std::size_t selected_count{};
        std::vector<GameInstallationRow> parsed;
        parsed.reserve(values->Size());
        for (std::uint32_t index = 0; index < values->Size(); ++index)
        {
            auto const value = values->GetAt(index);
            if (value.ValueType() != JsonValueType::Object)
            {
                return false;
            }
            GameInstallationRow row;
            if (!ParseGameInstallation(value.GetObject(), row) || !ids.emplace(row.id).second)
            {
                return false;
            }
            selected_count += row.selected ? 1U : 0U;
            parsed.emplace_back(std::move(row));
        }
        if (selected_count > 1)
        {
            return false;
        }
        rows = std::move(parsed);
        return true;
    }

    std::optional<MainWindow::GameInstallationRow> MainWindow::FindGameInstallation(
        std::string const& installation_id) const
    {
        auto const found = std::find_if(m_game_installations.begin(), m_game_installations.end(),
            [&installation_id](auto const& row)
            {
                return row.id == installation_id;
            });
        if (found == m_game_installations.end())
        {
            return std::nullopt;
        }
        return *found;
    }
}
