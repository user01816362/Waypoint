#pragma once

std::optional<winrt::hstring> ShowOpenJsonFile(
    winrt::hstring const& title,
    winrt::hstring const& file_type_label);

std::optional<winrt::hstring> ShowSaveJsonFile(
    winrt::hstring const& title,
    winrt::hstring const& file_type_label,
    winrt::hstring const& suggested_file_name);
