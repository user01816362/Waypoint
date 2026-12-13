#include "pch.h"
#include "WindowSupport.h"

namespace winrt::WaypointWindows::implementation
{
    using namespace waypoint_window_support;

    void MainWindow::RefreshProfiles(bool open_mods)
    {
        if (!m_core)
        {
            ProfilesList().Visibility(Visibility::Collapsed);
            ProfilesSearchBox().Visibility(Visibility::Collapsed);
            ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
            ProfilesEmptyText().Text(Text(L"CoreUnavailableStatus"));
            ProfilesEmptyText().Visibility(Visibility::Visible);
            EnableProfileActions(false);
            UpdateProfileFolderSyncControls();
            return;
        }
        try
        {
            auto const previous_selection = SelectedProfile();
            auto const previous_profile_id = previous_selection ? previous_selection->id : std::string{};
            m_updating_profiles = true;
            auto const profiles = m_core->Request(MakeCommand(open_mods ? L"open-mods" : L"list-profiles")).GetArray();
            std::vector<ProfileRow> rows;
            rows.reserve(profiles.Size());
            bool valid_response = true;
            for (auto const& value : profiles)
            {
                if (value.ValueType() != JsonValueType::Object)
                {
                    valid_response = false;
                    break;
                }
                auto const profile = value.GetObject();
                auto const id = TryGetString(profile, L"id");
                auto const name = TryGetString(profile, L"name");
                auto const target_value = TryGetObject(profile, L"target");
                auto const target_kind = target_value ? TryGetString(target_value, L"kind") : std::optional<hstring>{};
                std::optional<hstring> target_id;
                if (target_value && target_kind)
                {
                    if (*target_kind == L"installation")
                    {
                        target_id = TryGetString(target_value, L"installation_id");
                    }
                    else if (*target_kind == L"game")
                    {
                        target_id = TryGetString(target_value, L"game_id");
                    }
                }
                auto const target_display_name = TryGetString(profile, L"target_display_name");
                auto const revision = TryGetPositiveInteger(profile, L"revision");
                auto const installed_count = TryGetNonnegativeInteger(profile, L"installed_package_count");
                auto const enabled_count = TryGetNonnegativeInteger(profile, L"enabled_package_count");
                auto const active = profile.GetNamedValue(L"is_active", nullptr);
                if (!id || id->empty() || !name || name->empty() || !revision || !installed_count
                    || !enabled_count || *enabled_count > *installed_count
                    || !target_kind
                    || (*target_kind != L"unassigned" && *target_kind != L"installation" && *target_kind != L"game")
                    || ((*target_kind == L"installation" || *target_kind == L"game")
                        && (!target_id || target_id->empty()))
                    || !active || active.ValueType() != JsonValueType::Boolean)
                {
                    valid_response = false;
                    break;
                }
                rows.push_back(ProfileRow{
                    Utf8(*id),
                    Utf8(*name),
                    Utf8(*target_kind),
                    target_id ? std::optional<std::string>{Utf8(*target_id)} : std::nullopt,
                    target_display_name ? std::optional<std::string>{Utf8(*target_display_name)} : std::nullopt,
                    *revision,
                    *installed_count,
                    *enabled_count,
                    active.GetBoolean()
                });
            }
            if (!valid_response)
            {
                m_updating_profiles = false;
                if (m_profiles.empty())
                {
                    ProfilesList().Visibility(Visibility::Collapsed);
                    ProfilesSearchBox().Visibility(Visibility::Collapsed);
                    ProfilesNoSearchResultsText().Visibility(Visibility::Collapsed);
                    ProfilesEmptyText().Text(Text(L"ProfileListInvalidResponseStatus"));
                    ProfilesEmptyText().Visibility(Visibility::Visible);
                }
                UpdateProfileFolderSyncControls();
                SetStatus(Text(L"ProfileListInvalidResponseStatus"));
                return;
            }

            m_profiles = std::move(rows);
            ProfilesList().Items().Clear();
            for (auto const& row : m_profiles)
            {
                StackPanel item_content;
                item_content.Spacing(3);

                TextBlock title;
                title.Text(FromUtf8(row.name));
                title.FontWeight(winrt::Microsoft::UI::Text::FontWeights::SemiBold());
                title.TextWrapping(TextWrapping::Wrap);

                TextBlock details;
                details.Text(Text(L"ProfileRevisionLabel") + L" " + to_hstring(row.revision)
                    + L" · " + Text(L"ProfileInstalledPackageCountLabel") + L" "
                    + to_hstring(row.installed_package_count)
                    + L" · " + Text(L"ProfileEnabledPackageCountLabel") + L" "
                    + to_hstring(row.enabled_package_count)
                    + L" · " + ProfileTargetLabel(row)
                    + L" · " + Text(row.active ? L"ActiveProfileLabel" : L"InactiveProfileLabel"));
                details.TextWrapping(TextWrapping::Wrap);
                item_content.Children().Append(title);
                item_content.Children().Append(details);

                ListViewItem item;
                item.Content(item_content);
                ProfilesList().Items().Append(item);
            }
            auto const has_profiles = !m_profiles.empty();
            ProfilesList().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
            ProfilesSearchBox().Visibility(has_profiles ? Visibility::Visible : Visibility::Collapsed);
            ProfilesEmptyText().Text(Text(L"NoProfilesStatus"));
            ProfilesEmptyText().Visibility(has_profiles ? Visibility::Collapsed : Visibility::Visible);
            if (m_profiles.empty())
            {
                ActiveProfileSummary().Text(Text(L"NoActiveProfileStatus"));
                SetStatus(Text(L"NoProfilesStatus"));
            }
            else
            {
                auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
                {
                    return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
                });
                auto const previous = previous_profile_id.empty()
                    ? m_profiles.end()
                    : std::find_if(m_profiles.begin(), m_profiles.end(), [&previous_profile_id](auto const& profile)
                    {
                        return profile.id == previous_profile_id;
                    });
                if (active != m_profiles.end())
                {
                    ActiveProfileSummary().Text(Text(L"ActiveProfilePrefix") + L" " + FromUtf8(active->name));
                }
                else
                {
                    ActiveProfileSummary().Text(Text(L"NoActiveProfileStatus"));
                }
                if (previous != m_profiles.end())
                {
                    ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), previous)));
                }
                else if (active != m_profiles.end())
                {
                    ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
                }
                SetStatus(Text(L"ProfileCountPrefix") + L" " + to_hstring(m_profiles.size()));
            }
            m_updating_profiles = false;
            ApplyProfilesFilter();
            UpdateProfileFolderSyncControls();
        }
        catch (hresult_error const& error)
        {
            m_updating_profiles = false;
            UpdateProfileFolderSyncControls();
            ReportFailure(error);
        }
    }

    void MainWindow::ProfilesSearch_TextChanged(IInspectable const&, TextChangedEventArgs const&)
    {
        ApplyProfilesFilter();
    }

    void MainWindow::ApplyProfilesFilter()
    {
        if (!ProfilesSearchBox() || !ProfilesList() || !ProfilesNoSearchResultsText())
        {
            return;
        }

        auto const query = SearchKey(ProfilesSearchBox().Text());
        std::size_t visible_count{};
        auto const item_count = std::min<std::size_t>(m_profiles.size(), ProfilesList().Items().Size());
        for (std::size_t index = 0; index < item_count; ++index)
        {
            auto searchable = std::wstring(FromUtf8(m_profiles[index].name));
            std::transform(searchable.begin(), searchable.end(), searchable.begin(), [](wchar_t value)
            {
                return static_cast<wchar_t>(std::towlower(value));
            });
            auto const matches = query.empty() || searchable.find(query) != std::wstring::npos;
            auto const item = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(index)).try_as<ListViewItem>();
            if (item)
            {
                item.Visibility(matches ? Visibility::Visible : Visibility::Collapsed);
                visible_count += matches ? 1u : 0u;
            }
        }

        auto const no_matches = !query.empty() && !m_profiles.empty() && visible_count == 0;
        ProfilesNoSearchResultsText().Visibility(no_matches ? Visibility::Visible : Visibility::Collapsed);
        auto const selected_index = ProfilesList().SelectedIndex();
        if (selected_index >= 0 && static_cast<std::size_t>(selected_index) < item_count)
        {
            auto const selected = ProfilesList().Items().GetAt(static_cast<std::uint32_t>(selected_index)).try_as<ListViewItem>();
            if (selected && selected.Visibility() == Visibility::Collapsed)
            {
                m_updating_profiles = true;
                ProfilesList().SelectedIndex(-1);
                m_updating_profiles = false;
                EnableProfileActions(false);
                return;
            }
            if (selected)
            {
                EnableProfileActions(true);
            }
            else
            {
                EnableProfileActions(false);
            }
            return;
        }

        if (query.empty())
        {
            auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
            {
                return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
            });
            if (active != m_profiles.end())
            {
                m_updating_profiles = true;
                ProfilesList().SelectedIndex(static_cast<int>(std::distance(m_profiles.begin(), active)));
                m_updating_profiles = false;
                EnableProfileActions(true);
                return;
            }
        }
        EnableProfileActions(false);
    }

    std::optional<MainWindow::ProfileRow> MainWindow::ActiveProfile() const
    {
        auto const active = std::find_if(m_profiles.begin(), m_profiles.end(), [this](auto const& profile)
        {
            return profile.active && ProfileTargetMatchesSelectedInstallation(profile);
        });
        if (active == m_profiles.end())
        {
            return std::nullopt;
        }
        return *active;
    }

    std::optional<MainWindow::ProfileRow> MainWindow::SelectedProfile()
    {
        auto const index = ProfilesList().SelectedIndex();
        if (index < 0 || static_cast<std::size_t>(index) >= m_profiles.size())
        {
            return std::nullopt;
        }
        return m_profiles[static_cast<std::size_t>(index)];
    }

    bool MainWindow::ProfileTargetMatchesSelectedInstallation(ProfileRow const& profile) const
    {
        auto const selected = std::find_if(m_game_installations.begin(), m_game_installations.end(), [](auto const& row)
        {
            return row.selected;
        });
        if (selected == m_game_installations.end())
        {
            return profile.target_kind == "unassigned";
        }
        if (selected->identity_status == "game-validated" && selected->game_id)
        {
            return profile.target_kind == "game" && profile.target_id == selected->game_id;
        }
        return profile.target_kind == "installation"
            && profile.target_id == std::optional<std::string>{selected->id};
    }

    hstring MainWindow::ProfileTargetLabel(ProfileRow const& profile) const
    {
        if (profile.target_kind == "unassigned")
        {
            return Text(L"ProfileTargetUnassigned");
        }
        if (profile.target_kind == "installation")
        {
            auto const label = profile.target_display_name
                ? FromUtf8(*profile.target_display_name)
                : FromUtf8(profile.target_id.value_or(std::string{}));
            return Text(L"ProfileTargetInstallationPrefix") + L" " + label;
        }
        auto const label = profile.target_display_name
            ? FromUtf8(*profile.target_display_name)
            : FromUtf8(profile.target_id.value_or(std::string{}));
        return Text(L"ProfileTargetGamePrefix") + L" " + label;
    }
}
