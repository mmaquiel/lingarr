using System;
using System.Collections.Generic;
using System.Net;
using System.Net.Http;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using Lingarr.Core.Configuration;
using Lingarr.Server.Exceptions;
using Lingarr.Server.Interfaces.Services;
using Lingarr.Server.Services;
using Lingarr.Server.Services.Translation;
using Microsoft.Extensions.Logging;
using Microsoft.Extensions.Logging.Abstractions;
using Moq;
using Moq.Protected;
using Xunit;

namespace Lingarr.Server.Tests.Services.Translation;

public class LocalAiServiceTests
{
    private readonly Mock<ISettingService> _settingsMock;
    private readonly Mock<ILogger<LocalAiService>> _loggerMock;
    private readonly Mock<HttpMessageHandler> _httpMessageHandlerMock;
    private readonly HttpClient _httpClient;
    private readonly LocalAiService _service;

    public LocalAiServiceTests()
    {
        _settingsMock = new Mock<ISettingService>();
        _loggerMock = new Mock<ILogger<LocalAiService>>();
        _httpMessageHandlerMock = new Mock<HttpMessageHandler>();
        _httpClient = new HttpClient(_httpMessageHandlerMock.Object);

        _settingsMock.Setup(s => s.GetEncryptedSetting(It.IsAny<string>())).ReturnsAsync((string?)null);

        var languageCodeService = new LanguageCodeService();
        var requestTemplateService = new RequestTemplateService();
        _service = new LocalAiService(
            _settingsMock.Object,
            _httpClient,
            _loggerMock.Object,
            languageCodeService,
            requestTemplateService);
    }

    private Dictionary<string, string> GetDefaultSettings()
    {
        return new Dictionary<string, string>
        {
            { SettingKeys.Translation.LocalAi.Model, "test-model" },
            { SettingKeys.Translation.LocalAi.Endpoint, "http://localhost:8080/v1/chat/completions" },
            { SettingKeys.Translation.LocalAi.ChatRequestTemplate, "" },
            { SettingKeys.Translation.LocalAi.GenerateRequestTemplate, "" },
            { SettingKeys.Translation.AiPrompt, "Translate this." },
            { SettingKeys.Translation.AiContextPrompt, "" },
            { SettingKeys.Translation.AiContextPromptEnabled, "false" },
            { SettingKeys.Translation.RequestTimeout, "5" },
            { SettingKeys.Translation.MaxRetries, "3" },
            { SettingKeys.Translation.RetryDelay, "1" },
            { SettingKeys.Translation.RetryDelayMultiplier, "1" },
            { SettingKeys.Translation.LanguageCodeFormat, "false" }
        };
    }

    private static HttpResponseMessage SuccessResponse(string translated)
    {
        var json = $"{{\"choices\":[{{\"message\":{{\"content\":\"{translated}\"}}}}]}}";
        return new HttpResponseMessage
        {
            StatusCode = HttpStatusCode.OK,
            Content = new StringContent(json, Encoding.UTF8, "application/json")
        };
    }

    // A slow/unreachable local AI server surfaces as a TaskCanceledException from HttpClient
    // (its own Timeout elapsing, not the caller's cancellation token) or an HttpRequestException
    // (connection refused/reset). Reproduces the "HttpClient.Timeout of 300 seconds elapsing"
    // job failure: a single transient network hiccup on one subtitle line should be retried
    // using the existing MaxRetries/RetryDelay settings, not fail the whole translation job.
    [Fact]
    public async Task TranslateAsync_ShouldRetry_WhenHttpClientTimeoutElapses()
    {
        // Arrange
        _settingsMock.Setup(s => s.GetSettings(It.IsAny<IEnumerable<string>>())).ReturnsAsync(GetDefaultSettings());

        _httpMessageHandlerMock.Protected().SetupSequence<Task<HttpResponseMessage>>(
                "SendAsync",
                ItExpr.IsAny<HttpRequestMessage>(),
                ItExpr.IsAny<CancellationToken>())
            .ThrowsAsync(new TaskCanceledException(
                "The request was canceled due to the configured HttpClient.Timeout of 300 seconds elapsing.",
                new TimeoutException()))
            .ReturnsAsync(SuccessResponse("hola"));

        // Act
        var result = await _service.TranslateAsync("hello", "en", "es", null, null, null, CancellationToken.None);

        // Assert
        Assert.Equal("hola", result);
        _loggerMock.Verify(
            x => x.Log(
                LogLevel.Warning,
                It.IsAny<EventId>(),
                It.Is<It.IsAnyType>((v, t) => v.ToString()!.Contains("Retrying")),
                It.IsAny<Exception>(),
                It.IsAny<Func<It.IsAnyType, Exception?, string>>()),
            Times.Once);
    }

    [Fact]
    public async Task TranslateAsync_ShouldRetry_WhenConnectionFails()
    {
        // Arrange
        _settingsMock.Setup(s => s.GetSettings(It.IsAny<IEnumerable<string>>())).ReturnsAsync(GetDefaultSettings());

        _httpMessageHandlerMock.Protected().SetupSequence<Task<HttpResponseMessage>>(
                "SendAsync",
                ItExpr.IsAny<HttpRequestMessage>(),
                ItExpr.IsAny<CancellationToken>())
            .ThrowsAsync(new HttpRequestException("Connection refused"))
            .ReturnsAsync(SuccessResponse("hola"));

        // Act
        var result = await _service.TranslateAsync("hello", "en", "es", null, null, null, CancellationToken.None);

        // Assert
        Assert.Equal("hola", result);
    }

    [Fact]
    public async Task TranslateAsync_ShouldThrow_WhenNetworkErrorPersistsPastMaxRetries()
    {
        // Arrange
        _settingsMock.Setup(s => s.GetSettings(It.IsAny<IEnumerable<string>>())).ReturnsAsync(GetDefaultSettings());

        _httpMessageHandlerMock.Protected().Setup<Task<HttpResponseMessage>>(
                "SendAsync",
                ItExpr.IsAny<HttpRequestMessage>(),
                ItExpr.IsAny<CancellationToken>())
            .ThrowsAsync(new TaskCanceledException(
                "The request was canceled due to the configured HttpClient.Timeout of 300 seconds elapsing.",
                new TimeoutException()));

        // Act & Assert
        var ex = await Assert.ThrowsAsync<TranslationException>(
            () => _service.TranslateAsync("hello", "en", "es", null, null, null, CancellationToken.None));
        Assert.IsType<TaskCanceledException>(ex.InnerException);
    }

    [Fact]
    public async Task TranslateAsync_ShouldNotRetry_WhenCallerCancels()
    {
        // Arrange - the caller's own cancellation (job stopped/canceled) must propagate
        // immediately, not be treated as a retryable transient network error.
        _settingsMock.Setup(s => s.GetSettings(It.IsAny<IEnumerable<string>>())).ReturnsAsync(GetDefaultSettings());
        using var cts = new CancellationTokenSource();

        _httpMessageHandlerMock.Protected().Setup<Task<HttpResponseMessage>>(
                "SendAsync",
                ItExpr.IsAny<HttpRequestMessage>(),
                ItExpr.IsAny<CancellationToken>())
            .Returns(async (HttpRequestMessage _, CancellationToken _) =>
            {
                cts.Cancel();
                throw new TaskCanceledException("Canceled", null, cts.Token);
            });

        // Act & Assert
        await Assert.ThrowsAsync<TaskCanceledException>(
            () => _service.TranslateAsync("hello", "en", "es", null, null, null, cts.Token));
    }
}
