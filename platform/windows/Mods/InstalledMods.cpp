#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    winrt::fire_and_forget MainWindow::RefreshProfileModsAsync(std::string profile_id, std::uint64_t generation)
    {
        [[maybe_unused]] auto lifetime = get_strong();
        winrt::apartment_context ui_thread;
        auto command = MakeCommand(L"list-profile-mods");
        command.Insert(L"profile_id", JsonValue::CreateStringValue(FromUtf8(profile_id)));
        hstring error_message;
        std::vector<ProfileModRow> rows;
        std::map<std::string, std::string> profile_update_plan_sha256;
        std::uint64_t revision{};
        bool valid_result{};

        co_await winrt::resume_background();
        try
        {
            auto const result = m_core->Request(command).GetObject();
            auto const returned_profile_id = Utf8(result.GetNamedString(L"profile_id", L""));
            auto const raw_revision = result.GetNamedNumber(L"revision", -1.0);
            auto const mods = TryGetArray(result, L"mods");
            if (returned_profile_id == profile_id && std::isfinite(raw_revision) && raw_revision >= 0.0
                && std::floor(raw_revision) == raw_revision
                && raw_revision < static_cast<double>(std::numeric_limits<std::int64_t>::max()) && mods)
            {
                revision = static_cast<std::uint64_t>(raw_revision);
                rows.reserve(mods->Size());
                bool valid_rows = true;
                for (std::uint32_t index = 0; index < mods->Size(); ++index)
                {
                    auto const value = mods->GetAt(index);
                    if (value.ValueType() != JsonValueType::Object)
                    {
                        valid_rows = false;
                        break;
                    }
                    auto const mod = value.GetObject();
                    ProfileModRow row;
                    row.package_id = Utf8(mod.GetNamedString(L"package_id", L""));
                    row.version = Utf8(mod.GetNamedString(L"version", L""));
                    auto const enabled_value = mod.GetNamedValue(L"enabled", nullptr);
                    auto const source_value = mod.GetNamedObject(L"source", nullptr);
                    auto const dependencies = TryGetArray(mod, L"dependencies");
                    auto const config_override_value = mod.GetNamedValue(L"has_config_override", nullptr);
                    auto const config_json_value = mod.GetNamedValue(L"config_json", nullptr);
                    if (row.package_id.empty() || row.version.empty() || !enabled_value
                        || enabled_value.ValueType() != JsonValueType::Boolean || !source_value || !dependencies
                        || !config_override_value || config_override_value.ValueType() != JsonValueType::Boolean
                        || !config_json_value || config_json_value.ValueType() != JsonValueType::String)
                    {
                        valid_rows = false;
                        break;
                    }
                    row.enabled = enabled_value.GetBoolean();
                    row.has_config_override = config_override_value.GetBoolean();
                    row.config_json = Utf8(config_json_value.GetString());
                    JsonValue parsed_config{ nullptr };
                    if (row.config_json.size() > MaxProfileConfigBytes
                        || !JsonValue::TryParse(config_json_value.GetString(), parsed_config))
                    {
                        valid_rows = false;
                        break;
                    }

                    auto const kind = Utf8(source_value.GetNamedString(L"kind", L""));
                    std::optional<std::string> source_catalog_id;
                    if (kind == "local")
                    {
                        auto const filename = Utf8(source_value.GetNamedString(L"original_filename", L""));
                        auto const sha256 = Utf8(source_value.GetNamedString(L"sha256", L""));
                        if (filename.empty() || !IsSha256Hex(sha256))
                        {
                            valid_rows = false;
                            break;
                        }
                        row.source = "local\n" + filename + "\n" + sha256;
                    }
                    else if (kind == "catalog")
                    {
                        auto const catalog_id = Utf8(source_value.GetNamedString(L"catalog_id", L""));
                        if (catalog_id.empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        source_catalog_id = catalog_id;
                        row.source = "catalog\n" + catalog_id;
                    }
                    else
                    {
                        valid_rows = false;
                        break;
                    }

                    for (std::uint32_t dependency_index = 0; dependency_index < dependencies->Size(); ++dependency_index)
                    {
                        auto const dependency = dependencies->GetAt(dependency_index);
                        if (dependency.ValueType() != JsonValueType::String || dependency.GetString().empty())
                        {
                            valid_rows = false;
                            break;
                        }
                        if (!row.dependencies.empty()) row.dependencies += ", ";
                        row.dependencies += Utf8(dependency.GetString());
                    }
                    if (!valid_rows) break;

                    auto const read_optional_string = [&mod, &valid_rows](wchar_t const* name) -> std::optional<std::string>
                    {
                        auto const value = mod.GetNamedValue(name, nullptr);
                        if (!value)
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        if (value.ValueType() == JsonValueType::Null)
                        {
                            return std::nullopt;
                        }
                        if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                        {
                            valid_rows = false;
                            return std::nullopt;
                        }
                        return Utf8(value.GetString());
                    };
                    row.pinned_version = read_optional_string(L"pinned_version");
                    row.ignored_version = read_optional_string(L"ignored_version");
                    if (!valid_rows) break;

                    auto const raw_candidate = mod.GetNamedValue(L"update_candidate", nullptr);
                    if (!raw_candidate)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (!source_catalog_id)
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Null)
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else
                    {
                        if (raw_candidate.ValueType() != JsonValueType::Object)
                        {
                            valid_rows = false;
                            break;
                        }
                        auto const candidate_json = raw_candidate.GetObject();
                        ProfileModUpdateCandidate candidate;
                        auto const candidate_catalog_id = TryGetString(candidate_json, L"catalog_id");
                        auto const candidate_package_id = TryGetString(candidate_json, L"package_id");
                        auto const current_version = TryGetString(candidate_json, L"current_version");
                        auto const candidate_status = TryGetString(candidate_json, L"status");
                        auto const cache_freshness = TryGetString(candidate_json, L"cache_freshness");
                        auto const dependency_count_value = candidate_json.GetNamedValue(L"dependency_count", nullptr);
                        auto const artifact_value = candidate_json.GetNamedValue(L"artifact", nullptr);
                        auto const release_notes_value = candidate_json.GetNamedValue(L"release_notes", nullptr);
                        auto const freshness_is_valid = cache_freshness
                            && (*cache_freshness == L"fresh" || *cache_freshness == L"stale"
                                || *cache_freshness == L"clock-skew" || *cache_freshness == L"missing");
                        auto const status_is_valid = candidate_status
                            && (*candidate_status == L"available" || *candidate_status == L"up-to-date"
                                || *candidate_status == L"ignored" || *candidate_status == L"pinned"
                                || *candidate_status == L"blocked" || *candidate_status == L"metadata-unavailable");
                        if (!candidate_catalog_id || Utf8(*candidate_catalog_id) != *source_catalog_id
                            || !candidate_package_id || Utf8(*candidate_package_id) != row.package_id
                            || !current_version || Utf8(*current_version) != row.version
                            || !status_is_valid || !freshness_is_valid)
                        {
                            valid_rows = false;
                            break;
                        }
                        candidate.catalog_id = Utf8(*candidate_catalog_id);
                        candidate.package_id = Utf8(*candidate_package_id);
                        candidate.current_version = Utf8(*current_version);
                        candidate.status = Utf8(*candidate_status);
                        candidate.cache_freshness = Utf8(*cache_freshness);

                        auto const read_candidate_string = [&valid_rows](JsonObject const& object, wchar_t const* field)
                            -> std::optional<std::string>
                        {
                            auto const value = object.GetNamedValue(field, nullptr);
                            if (!value || value.ValueType() == JsonValueType::Null)
                            {
                                return std::nullopt;
                            }
                            if (value.ValueType() != JsonValueType::String || value.GetString().empty())
                            {
                                valid_rows = false;
                                return std::nullopt;
                            }
                            return Utf8(value.GetString());
                        };
                        auto const candidate_version = read_candidate_string(candidate_json, L"candidate_version");
                        (void)read_candidate_string(candidate_json, L"ignored_version");
                        auto const plan_sha256 = read_candidate_string(candidate_json, L"plan_sha256");
                        if (!valid_rows) break;
                        candidate.candidate_version = candidate_version;
                        candidate.reason_code = read_candidate_string(candidate_json, L"reason_code").value_or("");
                        if (!valid_rows) break;
                        static std::set<std::string> const valid_reason_codes{
                            "source-not-configured", "source-disabled", "catalog-refresh-required",
                            "invalid-installed-version", "invalid-pinned-version", "pinned-version-unavailable",
                            "platform-target-unavailable", "artifact-unavailable", "dependency-plan-blocked"
                        };
                        if (!candidate.reason_code.empty() && !valid_reason_codes.contains(candidate.reason_code))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (release_notes_value && release_notes_value.ValueType() == JsonValueType::String)
                        {
                            candidate.release_notes = Utf8(release_notes_value.GetString());
                        }

                        if (dependency_count_value)
                        {
                            if (dependency_count_value.ValueType() != JsonValueType::Number)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const count = TryGetNonnegativeInteger(candidate_json, L"dependency_count");
                            if (!count)
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.dependency_count = *count;
                        }
                        if (artifact_value && artifact_value.ValueType() != JsonValueType::Null)
                        {
                            if (artifact_value.ValueType() != JsonValueType::Object)
                            {
                                valid_rows = false;
                                break;
                            }
                            auto const artifact_json = artifact_value.GetObject();
                            auto const filename = TryGetString(artifact_json, L"filename");
                            auto const size_bytes = TryGetPositiveInteger(artifact_json, L"size_bytes");
                            auto const sha256 = TryGetString(artifact_json, L"sha256");
                            if (!filename || filename->empty() || !size_bytes || !sha256 || !IsSha256Hex(Utf8(*sha256)))
                            {
                                valid_rows = false;
                                break;
                            }
                            candidate.artifact = ProfileModUpdateArtifact{
                                Utf8(*filename), *size_bytes, Utf8(*sha256)
                            };
                        }
                        if (release_notes_value && release_notes_value.ValueType() != JsonValueType::Null
                            && release_notes_value.ValueType() != JsonValueType::String)
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available"
                            && (!candidate.candidate_version || !candidate.dependency_count
                                || !candidate.artifact || !plan_sha256 || !IsSha256Hex(*plan_sha256)))
                        {
                            valid_rows = false;
                            break;
                        }
                        if (candidate.status == "available")
                        {
                            profile_update_plan_sha256.emplace(row.package_id, *plan_sha256);
                        }
                        if (candidate.status == "ignored" && !candidate.candidate_version)
                        {
                            valid_rows = false;
                            break;
                        }
                        row.update_candidate = std::move(candidate);
                    }

                    auto const raw_order_value = mod.GetNamedValue(L"load_order_index", nullptr);
                    if (!raw_order_value)
                    {
                        valid_rows = false;
                        break;
                    }
                    if (raw_order_value.ValueType() == JsonValueType::Number)
                    {
                        auto const raw_order = raw_order_value.GetNumber();
                        if (std::isfinite(raw_order) && raw_order >= 0.0
                            && std::floor(raw_order) == raw_order
                            && raw_order < static_cast<double>(std::numeric_limits<std::int64_t>::max()))
                        {
                            row.load_order_index = static_cast<std::uint64_t>(raw_order);
                        }
                        else
                        {
                            valid_rows = false;
                            break;
                        }
                    }
                    else if (raw_order_value.ValueType() != JsonValueType::Null)
                    {
                        valid_rows = false;
                        break;
                    }
                    rows.emplace_back(std::move(row));
                }
                valid_result = valid_rows;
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
        if (generation != m_profile_mod_generation)
        {
            co_return;
        }
        m_profile_mods_loading = false;
        if (!error_message.empty())
        {
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            auto status = Text(L"ProfileModsLoadFailedStatus") + L" " + error_message;
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }
        if (!valid_result)
        {
            m_profile_mods.clear();
            m_profile_mods_profile_id.clear();
            m_updating_profile_mods = true;
            ProfileModsList().Items().Clear();
            m_updating_profile_mods = false;
            auto status = Text(L"ProfileModsInvalidResponseStatus");
            if (!m_profile_mod_refresh_notice.empty())
            {
                status = m_profile_mod_refresh_notice + L"\n" + status;
                m_profile_mod_refresh_notice = {};
            }
            ProfileModsStatusText().Text(status);
            ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
            if (m_configuration_dirty)
            {
                m_configuration_stale = true;
                ConfigurationEditorStatusText().Text(Text(L"ConfigurationRefreshFailedWithDraftStatus"));
            }
            RebuildConfigurationList();
            UpdateProfileModControls();
            co_return;
        }

        auto const previous_revision = m_profile_mods_revision;
        auto const previous_profile_id = m_profile_mods_profile_id;
        m_profile_mods = std::move(rows);
        m_profile_mods_profile_id = std::move(profile_id);
        m_profile_mods_revision = revision;
        if (m_configuration_dirty
            && (m_configuration_profile_id != m_profile_mods_profile_id
                || m_configuration_revision != m_profile_mods_revision
                || (previous_revision != 0 && previous_revision != revision && previous_profile_id != m_profile_mods_profile_id)))
        {
            m_configuration_stale = true;
            ConfigurationEditorStatusText().Text(Text(L"ConfigurationStaleDraftStatus"));
        }
        m_updating_profile_mods = true;
        ProfileModsList().Items().Clear();
        for (auto const& mod : m_profile_mods)
        {
            auto source_kind = mod.source.substr(0, mod.source.find('\n'));
            auto source = source_kind == "local" ? Text(L"ProfileModSourceLocal")
                : source_kind == "catalog" ? Text(L"ProfileModSourceCatalog") : Text(L"ProfileModSourceUnknown");
            auto display = FromUtf8(mod.package_id) + L" · " + FromUtf8(mod.version)
                + L" · " + Text(mod.enabled ? L"ProfileModEnabledInProfile" : L"ProfileModDisabledInProfile")
                + L" · " + source;
            if (mod.load_order_index)
            {
                display = display + L" · " + Text(L"ProfileModLoadOrderLabel") + L" " + to_hstring(*mod.load_order_index + 1);
            }

            StackPanel item_content;
            item_content.Spacing(4);
            TextBlock title;
            title.Text(display);
            title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
            title.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(title);
            CheckBox enabled;
            enabled.Content(box_value(Text(L"ModEnabledLabel")));
            enabled.IsChecked(box_value(mod.enabled).as<winrt::Windows::Foundation::IReference<bool>>());
            enabled.Tag(box_value(hstring(L"toggle")));
            AutomationProperties::SetName(enabled, Text(L"ModEnabledLabel") + L" " + FromUtf8(mod.package_id));
            auto const row_index = static_cast<std::int32_t>(ProfileModsList().Items().Size());
            enabled.Click([weak = get_weak(), row_index, previous = mod.enabled](IInspectable const& sender, RoutedEventArgs const& args)
            {
                sender.as<CheckBox>().IsChecked(box_value(previous).as<winrt::Windows::Foundation::IReference<bool>>());
                if (auto self = weak.get())
                {
                    self->ProfileModsList().SelectedIndex(row_index);
                    self->ProfileModAction_Click(sender, args);
                }
            });
            item_content.Children().Append(enabled);

            TextBlock update_status;
            update_status.Text(mod.update_candidate
                ? FormatProfileModUpdateStatus(*mod.update_candidate)
                : Text(L"ProfileModLocalUpdateUnavailableStatus"));
            update_status.TextWrapping(TextWrapping::Wrap);
            item_content.Children().Append(update_status);

            if (mod.update_candidate && mod.update_candidate->status == "available"
                && mod.update_candidate->candidate_version)
            {
                Button update_button;
                update_button.Content(winrt::box_value(Text(L"ProfileModUpdateButton")));
                update_button.Tag(box_value(FromUtf8(mod.package_id)));
                AutomationProperties::SetName(update_button,
                    Text(L"ProfileModUpdateButtonAutomationName") + L" " + FromUtf8(mod.package_id)
                    + L" " + FromUtf8(*mod.update_candidate->candidate_version));
                update_button.HorizontalAlignment(HorizontalAlignment::Left);
                update_button.Click({ this, &MainWindow::ProfileModUpdate_Click });
                item_content.Children().Append(update_button);
            }

            ListViewItem item;
            item.Content(item_content);
            if (auto const plan = profile_update_plan_sha256.find(mod.package_id);
                plan != profile_update_plan_sha256.end())
            {
                item.Tag(box_value(FromUtf8(plan->second)));
            }
            ProfileModsList().Items().Append(item);
        }
        m_updating_profile_mods = false;
        ProfileModDetailsText().Text(Text(L"ProfileModNoSelectionStatus"));
        ApplyProfileModsFilter();
        auto status = m_profile_mods.empty()
            ? Text(L"ProfileModsEmptyStatus")
            : Text(L"ProfileModsLoadedStatus") + L" " + to_hstring(m_profile_mods.size());
        if (!m_profile_mod_refresh_notice.empty())
        {
            status = m_profile_mod_refresh_notice + L"\n" + status;
            m_profile_mod_refresh_notice = {};
        }
        ProfileModsStatusText().Text(status);
        auto const active_profile = ActiveProfile();
        ConfigurationProfileContextText().Text(active_profile
            ? Text(L"ConfigurationActiveProfilePrefix") + L" " + FromUtf8(active_profile->name)
            : Text(L"ConfigurationNoActiveProfileStatus"));
        RebuildConfigurationList();
        UpdateProfileModControls();
    }
}
